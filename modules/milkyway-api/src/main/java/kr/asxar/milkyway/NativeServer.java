package kr.asxar.milkyway;

import io.github.fassionfruit.annotation.NativeLibrary;
import io.github.fassionfruit.annotation.NativeSymbol;

@NativeLibrary("milkyway_ffi")
public interface NativeServer {
    @NativeSymbol("milkyway_start")
    int start();

    @NativeSymbol("milkyway_stop")
    int stop();

    @NativeSymbol("milkyway_is_running")
    int isRunning();
}
