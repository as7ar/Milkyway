package kr.asxar.milkyway;

import io.github.fassionfruit.FFM;

public final class MilkyWay {
    private static final NativeServer NATIVE = FFM.load(NativeServer.class);

    private MilkyWay() {
    }

    public static void start() {
        check(NATIVE.start(), "start");
    }

    public static void stop() {
        check(NATIVE.stop(), "stop");
    }

    public static boolean isRunning() {
        return NATIVE.isRunning() != 0;
    }

    private static void check(int result, String operation) {
        if (result != 0) {
            throw new IllegalStateException("Failed to " + operation + " MilkyWay engine: " + result);
        }
    }
}
