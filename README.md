# MilkyWay

MilkyWay is an independent Minecraft: Bedrock Edition server project.

The server engine is written in Rust. The public extension API is Java 25, with native access provided through the Java Foreign Function & Memory API (FFM) and [FassionFruit](https://github.com/FassionFruit/fruit).

## Project structure

- `crates/`: Rust workspace
  - `milkyway`: server engine and lifecycle
  - `milkyway-ffi`: C ABI exported to the JVM
  - `milkyway-protocol`: Bedrock protocol types and implementation
  - `milkyway-world`: world model
  - `milkyway-entity`: entity model
  - `milkyway-scheduler`: tick scheduling
  - `milkyway-api`: shared engine API types
- `modules/milkyway-api/`: Java public API and native bootstrap

## Requirements

- Rust stable toolchain
- JDK 25+
- Gradle

## Build

```sh
cargo build --workspace
./gradlew :modules:milkyway-api:build
```

The Rust FFI library is produced as `milkyway_ffi` with a platform-specific shared-library extension. Make it available through the platform library search path before starting Java.

Java applications must enable native access:

```sh
java --enable-native-access=ALL-UNNAMED ...
```

## Current status

This is the initial engine/API foundation and lifecycle bridge. RakNet transport, Bedrock packet handling, authentication, player sessions, chunks, and gameplay are not implemented yet.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and subsystem separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol, gameplay, and Java extension API design.
- [FassionFruit](https://github.com/FassionFruit/fruit): Java FFM bindings.
