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

Modern Bedrock clients use NetherNet, a WebRTC-based transport. milkyway-network wraps the pinned MCBRS-NetherNet implementation and provides HTTP signaling, peer connections, bounded connection queues, connection caps, and shutdown handling. Client identity verification is fail-closed. Production mode loads the official Mojang OpenID metadata and RSA JWKS, verifies RS256 GameServerTokens, and refreshes signing keys in the background.

milkyway-protocol currently has wire-codec coverage for Bedrock 1.26.60 (protocol 2225) and 1.26.70 (protocol 2259). It includes versioned network settings, bounded batch compression, login token framing, handshake and disconnect packet codecs. The async server runtime accepts concurrent sessions, negotiates NetworkSettings, and parses Login. NetherNet signaling identity is verified in production mode; Login-token binding, client-data JWT validation, and the Bedrock handshake remain in M4. The Kotlin API starts and stops this runtime through FassionFruit-generated FFM bindings.

For local transport testing only:

```kotlin
MilkyWay.start(
    ServerConfig(
        allowUnauthenticated = true,
        bindAddress = "127.0.0.1:19132"
    )
)
```

allowUnauthenticated bypasses transport identity verification; it does not enable player login. Login is still rejected until M4. Never enable this on a public interface. The default server identity key is stored at data/nethernet/server_identity_key.pem and can be relocated with ServerConfig.identityPath.

This is protocol codec and pre-auth runtime coverage, not a claim that a retail client can complete login yet. See docs/protocol-support.md and ROADMAP.md.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and Bedrock networking separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol, gameplay, and plugin API design.
- [FassionFruit](https://github.com/FassionFruit/fruit): Java FFM bindings and native auto-binding.
- [Bedrock protocol documentation](https://wiki.bedrock.dev/): Bedrock packet and transport documentation.
