# MilkyWay

[![CI](https://github.com/as7ar/Milkyway/actions/workflows/ci.yml/badge.svg)](https://github.com/as7ar/Milkyway/actions/workflows/ci.yml)

MilkyWay is an independent Minecraft: Bedrock Edition server. It is a server application, not an embeddable server framework. The Rust executable owns the process, configuration, startup, runtime, and shutdown. Kotlin is reserved for the public plugin API; plugins are loaded by the server and do not start or stop it.

The server engine and protocol implementation are written in Rust. The public extension API is Kotlin-first and remains JVM-compatible with Java.

## Project structure

- `crates/`: Rust workspace
  - `milkyway`: server engine and executable
  - `milkyway-network`: NetherNet transport adapter
  - `milkyway-protocol`: Bedrock packet types and wire codecs
  - `milkyway-world`: world model
  - `milkyway-entity`: entity model
  - `milkyway-scheduler`: tick scheduling
  - `milkyway-api`: shared engine API types
- `modules/milkyway-api/`: public Kotlin plugin API (implementation is tracked in M6)
- `modules/milkyway-runtime/`: JVM-side plugin runtime/loader work
- `modules/milkyway-plugin/`: plugin development module

## Requirements

- Rust stable toolchain
- JDK 25+
- Gradle 9.0+

## Build

Build the server:

```sh
cargo build --release -p milkyway
```

Build the Kotlin API module:

```sh
./gradlew :modules:milkyway-api:build
```

## Run the server

Start with the default bind address and identity key path:

```sh
cargo run --release -p milkyway
```

Options:

- `--bind <IP:PORT>`: HTTP signaling bind address (default: `0.0.0.0:19132`)
- `--udp-bind <IP:PORT>`: WebRTC UDP bind address (default: same IP and port as `--bind`)
- `--public-ip <IP>`: public IP advertised in ICE candidates; repeatable for multiple addresses
- `--identity <PATH>`: server identity PEM path (default: `data/nethernet/server_identity_key.pem`)
- `--allow-unauthenticated`: disable transport identity verification for local testing only
- `--plugins <DIR>`: start a JVM and load plugin jars from the directory
- `--plugin-runtime <DIR>`: plugin runtime jars (default: `modules/milkyway-runtime/build/runtime`)
- `--help`: print usage

The default configuration uses TCP port `19132` for HTTP signaling and UDP port `19132` for WebRTC. Open or forward both protocols. For a host behind a 1:1 NAT with a stable public IP, pass `--public-ip` and keep the forwarded UDP port equal to the configured UDP bind port:

```sh
cargo run --release -p milkyway -- --public-ip <PUBLIC_IP>
```

For local transport testing:

```sh
cargo run -p milkyway -- --bind 127.0.0.1:19132 --allow-unauthenticated
```

Unauthenticated mode is intentionally opt-in and must never be exposed on a public interface. It bypasses transport identity verification; it does not enable player login. The server handles Ctrl+C and performs its bounded runtime shutdown.

## Plugins

Plugins run in a JVM embedded in the server process. `JAVA_HOME` must point to the JDK.

```sh
./gradlew :modules:milkyway-runtime:installRuntime :modules:milkyway-plugin:jar
cargo run --release -p milkyway -- --plugins modules/milkyway-plugin/build/libs
```

A plugin implements `MilkyWayPlugin` and registers its class name in `META-INF/services/kr.asxar.milkyway.MilkyWayPlugin`:

```kotlin
class WelcomePlugin : MilkyWayPlugin {
    override fun onEnable(server: Server) {
        server.on<PlayerJoinEvent> { server.broadcast("${it.player.name} joined the server") }
    }
}
```

Available now: join, quit and chat events, player list, messages, kick, slash commands and block placement (`air`, `stone`, `dirt`, `grass_block`, `cobblestone`, `oak_planks`, `glass`). Commands must be registered in `onEnable`. Entity APIs are not implemented yet.

## Protocol conformance

`cargo run -p milkyway --example conformance_dump -- 2259` prints server packets as `protocol id hex` lines, which can be decoded with [gophertunnel](https://github.com/Sandertv/gophertunnel) to check wire layouts.

## Networking and protocol status

Modern Bedrock clients use NetherNet, a WebRTC-based transport. milkyway-network wraps the pinned MCBRS-NetherNet implementation and provides HTTP signaling, peer connections, bounded connection queues, connection caps, and shutdown handling. Client identity verification is fail-closed. Production mode loads the official Mojang OpenID metadata and RSA JWKS, verifies RS256 GameServerTokens, and refreshes signing keys in the background.

milkyway-protocol currently has wire-codec coverage for Bedrock 1.26.60 (protocol 2225) and 1.26.70 (protocol 2259). It includes versioned network settings, bounded batch compression, login token framing, handshake and disconnect packet codecs. The async Rust server runtime accepts concurrent sessions, negotiates NetworkSettings, parses Login, validates the login identity and client-data JWT, and performs the handshake exchange in integration tests. Retail-client encryption and full player-session entry remain unverified.

This is protocol codec and pre-auth/authentication integration coverage, not a claim that a retail client can complete login and enter a world yet. See docs/protocol-support.md and ROADMAP.md.

## References

- [Pumpkin](https://github.com/pumpkin-mc/pumpkin): Rust server architecture and Bedrock networking separation.
- [PowerNukkitX](https://github.com/PowerNukkitX/PowerNukkitX): Bedrock protocol and plugin API design.
- [Bedrock protocol documentation](https://wiki.bedrock.dev/): Bedrock packet and transport documentation.
