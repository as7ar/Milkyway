plugins {
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}
rootProject.name = "MilkyWay"

include(
    "modules:milkyway-runtime",
    "modules:milkyway-api",
    "modules:milkyway-plugin"
)
