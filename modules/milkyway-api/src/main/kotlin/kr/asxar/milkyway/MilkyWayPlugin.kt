package kr.asxar.milkyway

/**
 * Entry point of a plugin, discovered through `META-INF/services/kr.asxar.milkyway.MilkyWayPlugin`.
 */
interface MilkyWayPlugin {
    fun onEnable(server: Server)

    fun onDisable() {}
}
