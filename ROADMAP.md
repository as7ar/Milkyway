# MilkyWay Roadmap

MilkyWay is an independent Minecraft: Bedrock Edition server. The server engine and protocol implementation are written in Rust; the public plugin API is Kotlin-first and remains JVM-compatible with Java.

This document is the source of truth for implementation order, scope, and milestone acceptance criteria. Update the checkboxes and status notes as work lands. A phase is not complete because its types or module skeletons exist: its acceptance criteria must pass.

## Project principles

- Implement the current Bedrock networking stack used by the target client versions. The current architecture targets **NetherNet over WebRTC**, not a new RakNet implementation. Revisit this only when compatibility research proves a version-specific transport change is required.
- Keep networking, protocol, gameplay, and public API concerns separated.
- Rust owns the server runtime and game implementation. Kotlin owns the public extension API. Use Java only where JVM interoperability requires it.
- Prefer FassionFruit FFM auto-binding for the Rust/JVM boundary; do not add a parallel hand-maintained binding system.
- Verify protocol behavior against authoritative documentation and working implementations. Avoid guessing packet layouts or authentication flows.
- Build vertical slices that can be tested end-to-end. Do not count empty modules, placeholder methods, or untested scaffolding as completed work.
- Keep resource limits, malformed-input handling, cancellation, and shutdown behavior explicit.
- Preserve existing Git history. Do not amend, rebase, squash, or rewrite pushed commits. Batch each coherent implementation unit into one new Conventional Commit on main, unless a branch is explicitly requested.

## Current repository baseline

- [x] Rust Cargo workspace exists under crates/.
- [x] Kotlin Gradle module exists under modules/milkyway-api/.
- [x] Rust FFI exports server start, stop, and running-state functions.
- [x] FassionFruit is configured to build/package the native library and generate JVM bindings.
- [x] Initial Bedrock batch codec exists.
- [x] NetherNet data-channel labels and message framing/reassembly exist.
- [ ] The server runtime owns a real network transport and active connection lifecycle.
- [ ] A Bedrock client can complete the full connection and login flow.
- [ ] A client can enter a world and perform basic gameplay.

The existing Nethernet framing code is a protocol building block, not a functioning WebRTC transport. M1 now adds a dedicated adapter crate over the MIT-licensed MCBRS-NetherNet implementation, pinned to a reviewed revision. HTTP signaling, peer connection setup, ICE/STUN/TURN behavior, DTLS/SCTP data channels, and identity/authentication are delegated to that transport dependency; MilkyWay-owned integration and compatibility tests remain outstanding.

## Milestones

### M0 — Project foundation

**Status: In progress / foundational skeleton exists**

- [x] Establish Rust workspace and crate boundaries.
- [x] Establish Kotlin API Gradle module.
- [x] Establish Rust C ABI and FFM auto-binding pipeline.
- [x] Add initial server lifecycle API.
- [ ] Define shared error and result conventions across engine, FFI, and Kotlin.
- [ ] Define configuration loading and validation.
- [ ] Add CI checks for formatting, linting, Rust tests, and Gradle build.

**Acceptance criteria**
- A clean checkout builds with the documented toolchain.
- Rust tests and the Kotlin/FFM build pass in CI.
- Native startup/shutdown failures are reported without panics crossing the FFI boundary.

### M1 — NetherNet transport

**Priority: Next**

Create a dedicated milkyway-network crate. Keep transport implementation separate from Bedrock packet definitions.

Implementation order:

1. [x] Research and document the target Bedrock versions' NetherNet signaling and transport requirements.
2. [x] Define the initial transport configuration, error, listener, and connection adapter types.
3. [ ] Use the pinned MCBRS-NetherNet host implementation for HTTP signaling and identity/signaling until compatibility tests justify replacing it.
4. [ ] Verify WebRTC ICE connectivity and DTLS/SCTP through MilkyWay-owned integration tests.
5. [ ] Negotiate the ReliableDataChannel and UnreliableDataChannel channels.
6. [ ] Integrate the existing NetherNet frame encoder/decoder with channel I/O.
7. [ ] Implement connection timeout, disconnect, cancellation, and cleanup behavior.
8. [ ] Add bounded per-connection queues and configurable resource limits.
9. [ ] Add transport-level integration tests and diagnostics.

**Acceptance criteria**
- Two local test peers can establish a WebRTC connection through the implemented signaling path.
- Both NetherNet data channels are negotiated with the expected reliability semantics.
- Reliable messages are delivered in order and fragmented messages are reassembled correctly.
- Unreliable messages are not silently treated as reliable.
- Disconnects and failed handshakes release all resources.
- Malformed or oversized frames cannot cause unbounded allocation.

### M2 — Bedrock protocol foundation

**Status: Partial implementation exists**

Continue in milkyway-protocol.

- [x] Initial Bedrock batch framing implementation.
- [ ] Add bounded binary reader/writer primitives.
- [ ] Add VarInt, VarLong, little-endian numeric, string, UUID, and byte-array codecs.
- [ ] Add packet trait and version-aware packet registry.
- [ ] Implement packet encode/decode with strict bounds checking.
- [ ] Implement compression negotiation and batch compression/decompression.
- [ ] Implement encryption primitives and packet encryption state required by the target login flow.
- [ ] Add golden tests using captured or independently verified protocol fixtures.
- [ ] Document supported Bedrock protocol versions.

**Acceptance criteria**
- Codec round-trip tests pass for all supported primitive and packet types.
- Invalid lengths, truncated input, unknown IDs, and decompression bombs are rejected safely.
- Packet fixtures match the documented wire format for each supported protocol version.

### M3 — Server networking and connection lifecycle

- [ ] Integrate milkyway-network into the server runtime.
- [ ] Add listener/server configuration and graceful startup/shutdown.
- [ ] Track connection states from transport establishment through login and disconnect.
- [ ] Add connection limits, idle timeouts, and per-IP/per-session resource limits where appropriate.
- [ ] Add structured connection events and useful operational logging.
- [ ] Expose stable lifecycle hooks internally without coupling the transport to gameplay.

**Acceptance criteria**
- The server accepts multiple concurrent transport connections.
- Each connection has isolated state and bounded resources.
- Shutdown closes listeners, sessions, tasks, and channels cleanly.

### M4 — Authentication and Bedrock login

- [ ] Implement the target version's login packet sequence.
- [ ] Parse and validate client identity data and JWT chains.
- [ ] Implement the required authentication and encryption handshake.
- [ ] Negotiate compression and resource-pack flow.
- [ ] Create and destroy player sessions safely.
- [ ] Handle invalid credentials, incompatible protocol versions, and interrupted logins.

**Acceptance criteria**
- A supported Bedrock client can complete authentication and reach the in-game state.
- Invalid or incomplete login flows fail with an appropriate disconnect reason.
- Sensitive tokens and identity data are never written to ordinary logs.

### M5 — World and gameplay foundation

Implement in milkyway-world and milkyway-entity, integrating through the engine rather than coupling these crates to the network implementation.

- [ ] Define world, dimension, chunk, section, block-state, and palette models.
- [ ] Implement chunk serialization for the target Bedrock protocol.
- [ ] Implement world storage and asynchronous chunk loading.
- [ ] Implement deterministic basic terrain generation.
- [ ] Define entity IDs, entity lifecycle, transforms, and attributes.
- [ ] Implement player spawn, movement, and basic collision.
- [ ] Implement block and entity interaction.
- [ ] Add inventory and item foundations.
- [ ] Add a minimal tick loop and deterministic scheduling.

**Acceptance criteria**
- A logged-in player can spawn into a generated world.
- The client receives valid chunks and can move around.
- Basic block interaction works without corrupting world state.
- Chunk loading and entity updates do not block the network event loop.

### M6 — Kotlin plugin API

Implement the public API in modules/milkyway-api and the runtime/loader in a separate module when the implementation requires it.

- [ ] Define plugin metadata and lifecycle.
- [ ] Implement plugin discovery, loading, enabling, disabling, and failure isolation.
- [ ] Define event API and listener registration.
- [ ] Define command API and command registration.
- [ ] Expose player, world, entity, inventory, and server APIs.
- [ ] Implement scheduler and task cancellation API.
- [ ] Implement configuration and permission APIs.
- [ ] Document Kotlin-first usage and Java interoperability.
- [ ] Keep native implementation details out of the public API.

**Acceptance criteria**
- A sample Kotlin plugin can be loaded, receive an event, register a command, and be disabled cleanly.
- Public API compatibility is tested and documented.
- A plugin failure does not crash the entire server unless explicitly configured as fatal.

### M7 — Operations, scalability, and ecosystem

- [ ] Add structured logs, metrics, health status, and profiling hooks.
- [ ] Profile allocations, packet throughput, tick time, and chunk generation.
- [ ] Optimize hot paths based on measurements rather than assumptions.
- [ ] Add persistence backends and safe save/shutdown behavior.
- [ ] Add proxy/server-to-server communication where required.
- [ ] Add permission and plugin isolation hardening.
- [ ] Add backup, recovery, and operational configuration documentation.
- [ ] Establish compatibility testing across supported Bedrock client versions.

**Acceptance criteria**
- Load tests demonstrate stable behavior under documented concurrency targets.
- Performance regressions are measurable in CI or repeatable benchmark suites.
- Operators can configure, monitor, back up, and safely shut down a server.

## Immediate execution plan

Work only on M1 until its acceptance criteria are met. Do not start gameplay systems or expand the public plugin API ahead of the transport.

1. Audit current NetherNet framing and identify missing protocol behavior.
2. Verify the target version's signaling, identity, ICE, and data-channel requirements against authoritative references and established implementations.
3. [x] Select and pin the MIT-licensed MCBRS-NetherNet Rust transport after reviewing its API, dependencies, identity handling, limits, and end-to-end tests.
4. [x] Add crates/milkyway-network as the MilkyWay-owned adapter around the transport dependency.
5. Establish MilkyWay-owned local peer-to-peer integration tests before wiring transport into the FFI or Kotlin API.
6. Integrate the working transport into milkyway::Server only after the transport crate passes its tests.

## Definition of done

A task is done only when:
- Its implementation is complete, not merely scaffolded.
- Relevant unit and integration tests pass.
- Error paths, limits, and shutdown behavior are covered.
- Formatting and lint checks pass.
- Documentation and this roadmap reflect the actual implementation state.
- The work is committed as a new Conventional Commit without rewriting existing history.
