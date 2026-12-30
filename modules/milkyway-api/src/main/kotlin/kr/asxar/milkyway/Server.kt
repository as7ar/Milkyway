package kr.asxar.milkyway

import java.util.function.Consumer

interface Player {
    val xuid: String
    val name: String

    fun sendMessage(message: String)
}

sealed class Event

class PlayerJoinEvent(val player: Player) : Event()

class PlayerQuitEvent(val player: Player) : Event()

class PlayerChatEvent(val player: Player, var message: String) : Event() {
    var isCancelled: Boolean = false
}

interface Server {
    val players: Collection<Player>

    fun broadcast(message: String)

    fun <E : Event> subscribe(type: Class<E>, listener: Consumer<E>)
}

inline fun <reified E : Event> Server.on(noinline listener: (E) -> Unit) {
    subscribe(E::class.java, Consumer(listener))
}
