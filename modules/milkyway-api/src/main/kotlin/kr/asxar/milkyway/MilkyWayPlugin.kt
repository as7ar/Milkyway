package kr.asxar.milkyway

/**
 * Entry point implemented by a Kotlin plugin loaded by the MilkyWay server.
 *
 * The server owns plugin discovery and lifecycle invocation. A plugin must
 * never start, stop, or embed the server process.
 */
interface MilkyWayPlugin {
    fun onEnable()

    fun onDisable()
}
