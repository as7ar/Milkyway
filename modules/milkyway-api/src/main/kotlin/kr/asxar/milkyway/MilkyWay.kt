package kr.asxar.milkyway

import kr.asxar.milkyway.internal.MilkyWayNative

data class ServerConfig(
    val port: Int = 19132,
    val bindLocalhost: Boolean = false,
    val allowUnauthenticated: Boolean = false,
) {
    init {
        require(port in 1..65535) { "Port must be between 1 and 65535" }
    }
}

object MilkyWay {
    @JvmStatic
    fun start(config: ServerConfig) {
        check(
            MilkyWayNative.milkyway_start_with_config(
                config.port,
                if (config.bindLocalhost) 1 else 0,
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
