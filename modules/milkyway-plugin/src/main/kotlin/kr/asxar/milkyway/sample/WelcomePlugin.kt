package kr.asxar.milkyway.sample

import kr.asxar.milkyway.MilkyWayPlugin
import kr.asxar.milkyway.PlayerChatEvent
import kr.asxar.milkyway.PlayerJoinEvent
import kr.asxar.milkyway.Server
import kr.asxar.milkyway.on

/** Sample plugin that greets players and answers `!online`. */
class WelcomePlugin : MilkyWayPlugin {
    override fun onEnable(server: Server) {
        server.on<PlayerJoinEvent> { event ->
            server.broadcast("${event.player.name} joined the server")
        }
        server.on<PlayerChatEvent> { event ->
            if (event.message != "!online") return@on
            event.isCancelled = true
            event.player.sendMessage("Online: ${server.players.joinToString { it.name }}")
        }
    }
}
