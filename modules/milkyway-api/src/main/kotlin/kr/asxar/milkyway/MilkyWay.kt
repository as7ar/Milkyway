package kr.asxar.milkyway

import io.github.fassionfruit.FFM

object MilkyWay {
    private val native = FFM.load(NativeServer::class.java)

    @JvmStatic
    fun start() {
        check(native.start(), "start")
    }

    @JvmStatic
    fun stop() {
        check(native.stop(), "stop")
    }

    @JvmStatic
    fun isRunning(): Boolean = native.isRunning() != 0

    private fun check(result: Int, operation: String) {
        check(result == 0) {
            "Failed to $operation MilkyWay engine: $result"
        }
    }
}
