package kr.asxar.milkyway

import io.github.fassionfruit.annotation.NativeLibrary
import io.github.fassionfruit.annotation.NativeSymbol

@NativeLibrary("milkyway_ffi")
internal interface NativeServer {
    @NativeSymbol("milkyway_start")
    fun start(): Int

    @NativeSymbol("milkyway_stop")
    fun stop(): Int

    @NativeSymbol("milkyway_is_running")
    fun isRunning(): Int
}
