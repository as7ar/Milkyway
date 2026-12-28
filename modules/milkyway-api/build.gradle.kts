plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.fassionfruit)
}

group = rootProject.group
version = rootProject.version

dependencies {
    api(libs.fassionfruit)
}

kotlin {
    jvmToolchain(25)
}

java {
    withSourcesJar()
    withJavadocJar()
}

fassionfruit {
    native {
        sourceDirectory.set(
            layout.projectDirectory.dir("../../crates/milkyway-ffi")
        )
    }
}
