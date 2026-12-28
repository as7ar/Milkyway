# MilkyWay

[![CI](https://github.com/as7ar/Milkyway/actions/workflows/ci.yml/badge.svg)](https://github.com/as7ar/Milkyway/actions/workflows/ci.yml)

MilkyWay is an independent Minecraft: Bedrock Edition server project.

The server engine and protocol implementation are written in Rust. The public extension API is written in Kotlin. Java is used only where JVM interoperability requires it.

## Project structure

- `crates/`: Rust workspace
  - `milkyway`: server engine and lifecycle
  - `milkyway-network`: NetherNet transport adapter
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

Applications using the Kotlin API must enable native access when starting the JVM:

```sh
java --enable-native-access=ALL-UNNAMED ...
```

## Networking and protocol status

Modern Bedrock clients use NetherNet, a WebRTC-based transport. milkyway-network wraps the pinned MCBRS-NetherNet implementation and provides HTTP signaling, peer connections, bounded connection queues, connection caps, and shutdown handling. Client identity verification is fail-closed and pluggable; production verifier setup and login authentication are still being integrated.

milkyway-protocol currently has wire-codec coverage for Bedrock 1.26.60 (protocol 2225) and 1.26.70 (protocol 2259). It includes versioned network settings, bounded batch compression, login token framing, handshake and disconnect packet codecs. This is protocol codec coverage, not a claim that a retail client can complete login yet. See docs/protocol-support.md and ROADMAP.md.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and Bedrock networking separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol, gameplay, and plugin API design.
- [FassionFruit](https://github.com/FassionFruit/fruit): Java FFM bindings and native auto-binding.
- [Bedrock protocol documentation](https://wiki.bedrock.dev/): Bedrock packet and transport documentation.
