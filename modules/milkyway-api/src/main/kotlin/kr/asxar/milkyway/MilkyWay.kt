package kr.asxar.milkyway

import java.lang.foreign.Arena
import kr.asxar.milkyway.internal.MilkyWayNative

data class ServerConfig(
    val bindAddress: String,
    val identityPath: String,
    val allowUnauthenticated: Boolean = false,
)

object MilkyWay {
    @JvmStatic
    fun start(config: ServerConfig) {
        Arena.ofConfined().use { arena ->
            val bindAddress = arena.allocateFrom(config.bindAddress)
            val identityPath = arena.allocateFrom(config.identityPath)
            check(
                MilkyWayNative.milkyway_start_with_config(
                    bindAddress,
                    identityPath,
                    config.allowUnauthenticated,
                ),
                "start",
            )
        }
    }

    @JvmStatic
    fun stop() {
        check(MilkyWayNative.milkyway_stop(), "stop")
    }

    @JvmStatic
    fun isRunning(): Boolean = MilkyWayNative.milkyway_is_running() != 0

    @JvmStatic
    fun boundPort(): Int = MilkyWayNative.milkyway_bound_port().toInt()

    private fun check(result: Int, operation: String) {
        check(result == 0) {
            "Failed to $operation MilkyWay engine: $result"
        }
    }
}
