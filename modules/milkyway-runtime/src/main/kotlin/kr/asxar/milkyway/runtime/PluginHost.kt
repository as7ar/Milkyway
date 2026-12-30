package kr.asxar.milkyway.runtime

import java.io.File
import java.net.URLClassLoader
import java.util.ServiceLoader
import java.util.concurrent.ConcurrentHashMap
import java.util.function.Consumer
import kr.asxar.milkyway.CommandHandler
import kr.asxar.milkyway.Event
import kr.asxar.milkyway.MilkyWayPlugin
import kr.asxar.milkyway.Player
import kr.asxar.milkyway.PlayerChatEvent
import kr.asxar.milkyway.PlayerJoinEvent
import kr.asxar.milkyway.PlayerQuitEvent
import kr.asxar.milkyway.Server

object PluginHost : Server {
    private class Listener(val type: Class<out Event>, val handler: Consumer<Event>)

    private class NativePlayer(override val xuid: String, override val name: String) : Player {
        override fun sendMessage(message: String) = send(xuid, message)

        override fun kick(reason: String) = kickPlayer(xuid, reason)
    }

    private class RegisteredCommand(val description: String, val handler: CommandHandler)

    private val registry = ConcurrentHashMap<String, RegisteredCommand>()
    private val commandName = Regex("[a-z0-9_-]+")
    private val online = ConcurrentHashMap<String, Player>()
    private val listeners = mutableListOf<Listener>()
    private val plugins = mutableListOf<MilkyWayPlugin>()
    private val loaders = mutableListOf<URLClassLoader>()

    override val players: Collection<Player>
        get() = online.values.toList()

    override fun broadcast(message: String) = send(null, message)

    override fun setBlock(x: Int, y: Int, z: Int, block: String) = placeBlock(x, y, z, block)

    override fun registerCommand(name: String, description: String, handler: CommandHandler) {
        require(commandName.matches(name)) { "Command names must be lowercase: $name" }
        val previous = registry.putIfAbsent(name, RegisteredCommand(description, handler))
        require(previous == null) { "Command already registered: $name" }
    }

    @Suppress("UNCHECKED_CAST")
    override fun <E : Event> subscribe(type: Class<E>, listener: Consumer<E>) {
        synchronized(listeners) { listeners.add(Listener(type, listener as Consumer<Event>)) }
    }

    @JvmStatic
    private external fun send(xuid: String?, message: String)

    @JvmStatic
    private external fun kickPlayer(xuid: String, reason: String)

    @JvmStatic
    private external fun placeBlock(x: Int, y: Int, z: Int, block: String)

    @JvmStatic
    fun commands(): Array<String> =
        registry.entries.sortedBy { it.key }.map { "${it.key}\t${it.value.description}" }.toTypedArray()

    @JvmStatic
    fun execute(xuid: String, line: String): Boolean {
        val player = online[xuid] ?: return false
        val parts = line.removePrefix("/").split(' ').filter { it.isNotEmpty() }
        val command = registry[parts.firstOrNull() ?: return false] ?: return false
        isolated { command.handler.execute(player, parts.drop(1)) }
        return true
    }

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
        registry.clear()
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
