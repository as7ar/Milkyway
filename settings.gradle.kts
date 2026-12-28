plugins {
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}

rootProject.name = "MilkyWay"

include(
    "modules:milkyway-api",
    "modules:milkyway-runtime",
    "modules:milkyway-plugin",
)
