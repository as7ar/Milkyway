plugins {
    alias(libs.plugins.kotlin.jvm)
}

group = rootProject.group
version = rootProject.version

dependencies {
    implementation(project(":modules:milkyway-api"))
}

kotlin {
    jvmToolchain(25)
}

tasks.register<Sync>("installRuntime") {
    from(tasks.jar)
    from(configurations.runtimeClasspath)
    into(layout.buildDirectory.dir("runtime"))
}
