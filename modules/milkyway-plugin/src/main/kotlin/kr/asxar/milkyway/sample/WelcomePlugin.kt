package kr.asxar.milkyway.sample

import kr.asxar.milkyway.MilkyWayPlugin
import kr.asxar.milkyway.PlayerChatEvent
import kr.asxar.milkyway.PlayerJoinEvent
import kr.asxar.milkyway.Server
import kr.asxar.milkyway.on

class WelcomePlugin : MilkyWayPlugin {
    override fun onEnable(server: Server) {
        server.registerCommand("leave", "Disconnect from the server") { player, _ ->
            player.kick("Bye")
        }
        server.registerCommand("place", "place <x> <y> <z> <block>") { player, args ->
            val position = args.take(3).mapNotNull { it.toIntOrNull() }
            if (args.size != 4 || position.size != 3) {
                player.sendMessage("Usage: /place <x> <y> <z> <block>")
                return@registerCommand
            }
            server.setBlock(position[0], position[1], position[2], args[3])
        }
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
