plugins {
    alias(libs.plugins.kotlin.jvm)
}

group = rootProject.group
version = rootProject.version

dependencies {
    compileOnly(project(":modules:milkyway-api"))
}

kotlin {
    jvmToolchain(25)
}
