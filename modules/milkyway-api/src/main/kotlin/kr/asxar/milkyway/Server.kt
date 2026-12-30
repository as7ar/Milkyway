package kr.asxar.milkyway

import java.util.function.Consumer

/** A player currently connected to the server. */
interface Player {
    val xuid: String
    val name: String

    fun sendMessage(message: String)
}

/** Base type of every server event. */
sealed class Event

/** Fired after a player enters the world. */
class PlayerJoinEvent(val player: Player) : Event()

/** Fired after a player leaves the server. */
class PlayerQuitEvent(val player: Player) : Event()

/** Fired before a chat message is broadcast. */
class PlayerChatEvent(val player: Player, var message: String) : Event() {
    var isCancelled: Boolean = false
}

/** Server facade handed to each plugin. */
interface Server {
    val players: Collection<Player>

    fun broadcast(message: String)

    fun <E : Event> subscribe(type: Class<E>, listener: Consumer<E>)
}

/** Kotlin shorthand for [Server.subscribe]. */
inline fun <reified E : Event> Server.on(noinline listener: (E) -> Unit) {
    subscribe(E::class.java, Consumer(listener))
}
