plugins {
    `java-library`
}

group = rootProject.group
version = rootProject.version

dependencies {
    api(libs.fassionfruit)
}

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(25)
    }
    withSourcesJar()
    withJavadocJar()
}
