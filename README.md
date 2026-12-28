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
- Gradle

## Build

```sh
cargo build --workspace
./gradlew :modules:milkyway-api:build
```

The Rust FFI library is produced as `milkyway_ffi` with a platform-specific shared-library extension. Make it available through the platform library search path before starting the JVM.

Applications must enable native access when starting the JVM:

```sh
java --enable-native-access=ALL-UNNAMED ...
```

## Networking direction

Modern Bedrock networking is based on NetherNet and WebRTC. RakNet is retained only as a possible legacy transport. The protocol crate currently provides the uncompressed Bedrock game-packet batch framing; compression negotiation, NetherNet signaling, ICE, DTLS, SCTP data channels, authentication, player sessions, chunks, and gameplay are not implemented yet.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and Bedrock networking separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol, gameplay, and plugin API design.
- [FassionFruit](https://github.com/FassionFruit/fruit): Java FFM bindings for the Kotlin/JVM native bridge.
- [Bedrock protocol documentation](https://wiki.bedrock.dev/): Bedrock packet and transport documentation.
