package kr.asxar.milkyway.runtime

import java.io.File
import java.net.URLClassLoader
import java.util.ServiceLoader
import java.util.concurrent.ConcurrentHashMap
import java.util.function.Consumer
import kr.asxar.milkyway.Event
import kr.asxar.milkyway.MilkyWayPlugin
import kr.asxar.milkyway.Player
import kr.asxar.milkyway.PlayerChatEvent
import kr.asxar.milkyway.PlayerJoinEvent
import kr.asxar.milkyway.PlayerQuitEvent
import kr.asxar.milkyway.Server

/** JVM side of the plugin bridge, invoked by the native server from a single thread. */
object PluginHost : Server {
    private class Listener(val type: Class<out Event>, val handler: Consumer<Event>)

    private class NativePlayer(override val xuid: String, override val name: String) : Player {
        override fun sendMessage(message: String) = send(xuid, message)
    }

    private val online = ConcurrentHashMap<String, Player>()
    private val listeners = mutableListOf<Listener>()
    private val plugins = mutableListOf<MilkyWayPlugin>()
    private val loaders = mutableListOf<URLClassLoader>()

    override val players: Collection<Player>
        get() = online.values.toList()

    override fun broadcast(message: String) = send(null, message)

    @Suppress("UNCHECKED_CAST")
    override fun <E : Event> subscribe(type: Class<E>, listener: Consumer<E>) {
        synchronized(listeners) { listeners.add(Listener(type, listener as Consumer<Event>)) }
    }

    @JvmStatic
    private external fun send(xuid: String?, message: String)

    @JvmStatic
    fun load(directory: String) {
        val jars = File(directory).listFiles { file -> file.extension == "jar" } ?: return
        jars.sortedBy { it.name }.forEach(::loadJar)
    }

    @JvmStatic
    fun join(xuid: String, name: String) {
        val player = NativePlayer(xuid, name)
        online[xuid] = player
        fire(PlayerJoinEvent(player))
    }

    @JvmStatic
    fun quit(xuid: String) {
        val player = online.remove(xuid) ?: return
        fire(PlayerQuitEvent(player))
    }

    @JvmStatic
    fun chat(xuid: String, message: String): String? {
        val player = online[xuid] ?: return null
        val event = PlayerChatEvent(player, message)
        fire(event)
        if (event.isCancelled) return null
        return event.message
    }

    @JvmStatic
    fun shutdown() {
        plugins.asReversed().forEach { plugin -> isolated { plugin.onDisable() } }
        plugins.clear()
        synchronized(listeners) { listeners.clear() }
        loaders.forEach { loader -> isolated { loader.close() } }
        loaders.clear()
    }

    private fun loadJar(jar: File) = isolated {
        val loader = URLClassLoader(arrayOf(jar.toURI().toURL()), javaClass.classLoader)
        loaders.add(loader)
        ServiceLoader.load(MilkyWayPlugin::class.java, loader).forEach { plugin ->
            isolated {
                plugin.onEnable(this)
                plugins.add(plugin)
                println("Enabled plugin ${plugin.javaClass.name}")
            }
        }
    }

    private fun fire(event: Event) {
        val matching = synchronized(listeners) { listeners.filter { it.type.isInstance(event) } }
        matching.forEach { listener -> isolated { listener.handler.accept(event) } }
    }

    private fun isolated(action: () -> Unit) {
        try {
            action()
        } catch (error: Throwable) {
            error.printStackTrace()
        }
    }
}
