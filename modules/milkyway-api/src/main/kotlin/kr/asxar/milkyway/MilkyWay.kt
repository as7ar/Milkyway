package kr.asxar.milkyway

import kr.asxar.milkyway.internal.MilkyWayNative

object MilkyWay {
    @JvmStatic
    fun start() {
        check(MilkyWayNative.milkyway_start(), "start")
    }

    @JvmStatic
    fun stop() {
        check(MilkyWayNative.milkyway_stop(), "stop")
    }

    @JvmStatic
    fun isRunning(): Boolean = MilkyWayNative.milkyway_is_running() != 0

    private fun check(result: Int, operation: String) {
        check(result == 0) {
            "Failed to $operation MilkyWay engine: $result"
        }
    }
}
