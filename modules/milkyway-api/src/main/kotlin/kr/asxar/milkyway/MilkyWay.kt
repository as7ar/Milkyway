package kr.asxar.milkyway

import kr.asxar.milkyway.internal.MilkyWayNative

/**
 * allowUnauthenticated bypasses transport identity verification only.
 * Login remains fail-closed until the authentication milestone is complete.
 * Never enable this on a public interface.
 */
data class ServerConfig(
    val allowUnauthenticated: Boolean = false,
    val bindAddress: String = "0.0.0.0:19132",
    val identityPath: String = "data/nethernet/server_identity_key.pem",
)

object MilkyWay {
    @JvmStatic
    fun start(config: ServerConfig = ServerConfig()) {
        check(
            MilkyWayNative.milkyway_start_with_config(
                config.bindAddress,
                config.identityPath,
                if (config.allowUnauthenticated) 1 else 0,
            ),
            "start",
        )
    }

    @JvmStatic
    fun stop() {
        check(MilkyWayNative.milkyway_stop(), "stop")
    }

    @JvmStatic
    fun isRunning(): Boolean = MilkyWayNative.milkyway_is_running() != 0

    @JvmStatic
    fun boundPort(): Int = MilkyWayNative.milkyway_bound_port()

    private fun check(result: Int, operation: String) {
        check(result == 0) {
            "Failed to $operation MilkyWay engine: $result"
        }
    }
}
