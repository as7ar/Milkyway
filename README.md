# MilkyWay

MilkyWay is an independent Minecraft: Bedrock Edition server project.

The server engine and protocol implementation are written in Rust. The public extension API is written in Kotlin. Java is used only where JVM interoperability requires it.

## Project structure

- `crates/`: Rust workspace
  - `milkyway`: server engine and lifecycle
  - `milkyway-ffi`: C ABI used by the JVM API
  - `milkyway-protocol`: Bedrock packet types and wire codecs
  - `milkyway-world`: world model
  - `milkyway-entity`: entity model
  - `milkyway-scheduler`: tick scheduling
  - `milkyway-api`: shared engine API types
- `modules/milkyway-api/`: public Kotlin API and native bootstrap

## Requirements

- Rust stable toolchain
- JDK 25+
- Gradle 9.0+

## Build

```sh
./gradlew :modules:milkyway-api:build
```

FassionFruit automatically builds the Rust FFI crate, extracts its exported C ABI declarations, generates Java bindings, and packages the native library into the API JAR. No crate `build.rs` or manually maintained FFM interface is required.

Applications using the Kotlin API must enable native access when starting the JVM:

```sh
java --enable-native-access=ALL-UNNAMED ...
```

## Networking

Modern Bedrock clients use NetherNet, a WebRTC-based transport. The protocol crate now includes the two NetherNet data-channel labels and message framing, including reliable-channel fragmentation and reassembly. HTTP signaling, WebRTC peer connections, identity assertions, authentication, player sessions, compression negotiation, chunks, and gameplay are not implemented yet.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and Bedrock networking separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol, gameplay, and plugin API design.
- [FassionFruit](https://github.com/FassionFruit/fruit): Java FFM bindings and native auto-binding.
- [Bedrock protocol documentation](https://wiki.bedrock.dev/): Bedrock packet and transport documentation.
