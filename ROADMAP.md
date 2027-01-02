# MilkyWay Roadmap

MilkyWay is an independent Minecraft: Bedrock Edition server. The server engine and protocol implementation are written in Rust; the public plugin API is Kotlin-first and remains JVM-compatible with Java.

This document is the source of truth for implementation order, scope, and milestone acceptance criteria. Update the checkboxes and status notes as work lands. A phase is not complete because its types or module skeletons exist: its acceptance criteria must pass.

## Project principles

- **Stability is the highest project priority.** Prefer correctness, bounded resource use, predictable failure behavior, security, and maintainability over feature count or short-term performance.
- Treat every library and architecture choice as provisional. Compare actively maintained alternatives, inspect licenses and failure modes, and replace dependencies or designs whenever evidence shows a safer, more reliable option. Do not preserve a choice merely because implementation has started.
- Implement the current Bedrock networking stack used by the target client versions. The current architecture targets **NetherNet over WebRTC**, not a new RakNet implementation. Revisit this only when compatibility research proves a version-specific transport change is required.
- Keep networking, protocol, gameplay, and public API concerns separated.
- Rust owns the server runtime and game implementation. Kotlin owns the public extension API. Use Java only where JVM interoperability requires it.
- The Rust server executable owns process startup, configuration, runtime, and shutdown. The Kotlin plugin API must never expose server bootstrap or embed the server engine.
- Verify protocol behavior against authoritative documentation and working implementations. Avoid guessing packet layouts or authentication flows.
- Build vertical slices that can be tested end-to-end. Do not count empty modules, placeholder methods, or untested scaffolding as completed work.
- Keep resource limits, malformed-input handling, cancellation, and shutdown behavior explicit.
- Every externally driven queue must be bounded or have an explicit, reviewed reason not to be. Define overload behavior instead of allowing memory growth to be implicit.
- Pin or lock production dependencies, audit transitive dependencies and licenses, and test dependency upgrades before adopting them.
- Preserve existing Git history. Do not amend, rebase, squash, or rewrite pushed commits. Batch each coherent implementation unit into one new Conventional Commit on main, unless a branch is explicitly requested.

## Current repository baseline

- [x] Rust Cargo workspace exists under crates/.
- [x] Kotlin Gradle module exists under modules/milkyway-api/.
- [x] The Rust server crate provides an executable entry point with CLI configuration and graceful Ctrl+C shutdown.
- [x] Initial Bedrock batch codec exists.
- [x] NetherNet framing prototype reviewed and superseded by the selected transport's framing and reassembly implementation; no duplicate framing layer is used.
- [x] The server runtime owns a real network transport and active connection lifecycle.
- [ ] A Bedrock client can complete the full connection and login flow.
- [ ] A client can enter a world and perform basic gameplay.

The initial in-house NetherNet framing prototype has been removed from the protocol crate because the transport dependency already owns framing, fragmentation, and reassembly. Keeping two implementations would create unnecessary protocol drift. M1 currently uses a dedicated adapter over the MIT-licensed MCBRS-NetherNet implementation, pinned to a reviewed revision. This is a provisional choice, not a permanent commitment. The Apache-2.0 bedrock-crustaceans/nethernet project is also being evaluated because its Sans-I/O core and Tokio adapter offer a useful separation of protocol state from runtime I/O, and it has dedicated HTTP signaling integration tests. However, the inspected project version is 0.1.1 and the reviewed evidence does not yet establish the same retail Bedrock client result recorded by MCBRS-NetherNet. The current MCBRS revision records a successful retail Bedrock connection through identity validation, signed answer acceptance, data-channel establishment, and receipt of RequestNetworkSettings (protocol 2225). Therefore MCBRS remains the provisional choice based on client-compatibility evidence, not familiarity. A replacement must demonstrate at least equivalent retail-client compatibility plus stronger security, load, cancellation, and resource-bound behavior before adoption. The adapter enforces a bounded queue and a hard cap on established/queued connections. It also fails closed unless client identity verification is configured as required; unauthenticated mode must be explicitly enabled for local testing.

## Milestones

### M0 — Project foundation

**Status: Complete**

- [x] Establish Rust workspace and crate boundaries.
- [x] Establish Kotlin API Gradle module.
- [x] Add the Rust server executable with CLI configuration and graceful Ctrl+C shutdown.
- [x] Define typed server configuration defaults and validate runtime timeouts, connection limits, and authentication mode before accepting traffic.
- [x] Add CI checks for Rust workspace tests and Gradle build.

**Acceptance criteria**
- A clean checkout builds the Rust server executable and Kotlin API module.
- Rust tests and the Kotlin API build pass in CI.
- Startup failures are reported to stderr and shutdown completes within the runtime's configured grace period.

### M1 — NetherNet transport

**Status: Complete (transport adapter verified; server-runtime integration is M3)**

Create a dedicated milkyway-network crate. Keep transport implementation separate from Bedrock packet definitions.

Implementation order:

1. [x] Research and document the target Bedrock versions' NetherNet signaling and transport requirements.
2. [x] Define the initial transport configuration, error, listener, and connection adapter types.
3. [x] Add a bounded established-connection queue and hard connection cap; reject excess sessions instead of allowing unbounded queue growth, with capacity recovery covered by integration tests.
4. [x] Require verified client identity by default; permit unauthenticated connections only through an explicit local-testing option.
5. [x] Compare MCBRS-NetherNet with the Sans-I/O bedrock-crustaceans/nethernet stack; retain MCBRS provisionally because of recorded retail-client compatibility evidence, and repeat the evaluation before stabilizing the transport API.
6. [x] Verify local WebRTC ICE connectivity and DTLS/SCTP through a MilkyWay-owned integration test.
7. [x] Negotiate and verify the ReliableDataChannel and UnreliableDataChannel channels.
8. [x] Delegate NetherNet framing, fragmentation, and reassembly to the selected transport; keep the Bedrock protocol layer above transport payloads.
9. [x] Verify accept/receive cancellation, remote disconnect detection, connection-cap recovery after disconnect, failed-auth rejection, and signaling shutdown with bounded integration-test timeouts.
10. [x] Delegate bounded per-connection queues, byte budgets, and message-size limits to the selected transport; expose its resource configuration.
11. [x] Add transport-level integration tests for reliable/unreliable delivery, fragmentation, admission limits, authentication rejection, shutdown, and oversized unreliable payload rejection; add structured admission diagnostics.
12. [x] Advertise MilkyWay's actual latest supported Bedrock protocol and world metadata through the NetherNet `/v1/join` endpoint instead of the transport library's placeholder defaults.
13. [x] Bind WebRTC UDP to a predictable port by default and expose explicit UDP bind and public ICE IP options for NAT deployments.

**Acceptance criteria**
- Two local test peers can establish a WebRTC connection through the implemented signaling path.
- Both NetherNet data channels are negotiated with the expected reliability semantics.
- Reliable messages are delivered in order and fragmented messages are reassembled correctly.
- Unreliable messages are not silently treated as reliable.
- Disconnects, failed handshakes, queued-session shutdown, and dropped connection handles release transport-owned resources. Active handles are explicitly caller-owned; coordinated server-runtime shutdown is covered by M3.
- Malformed or oversized frames cannot cause unbounded allocation.

### M2 — Bedrock protocol foundation

**Status: Complete (wire-codec foundation; runtime integration is M3 and authentication is M4)**

Continue in milkyway-protocol.

Compression framing is disabled before negotiation. After `NetworkSettings`, each NetherNet batch carries one algorithm byte: `0x00` raw DEFLATE, `0x01` raw Snappy block, or `0xFF` uncompressed. The decoder caps compressed input and decompressed output at `MAX_BATCH_SIZE`; Snappy's declared output length is checked before allocation, and DEFLATE is streamed into a bounded output buffer with trailing bytes rejected.

- [x] Initial Bedrock batch packet framing without the RakNet-only `0xFE` marker for NetherNet payloads.
- [x] Add bounded binary reader/writer primitives.
- [x] Add VarInt, VarLong, little-endian numeric, string, UUID, and byte-array codecs.
- [x] Add packet trait and version-aware packet registry.
- [x] Implement initial RequestNetworkSettings and versioned NetworkSettings packet encode/decode with strict bounds checking.
- [x] Implement bounded compression framing and batch compression/decompression for negotiated raw DEFLATE, raw Snappy, and uncompressed batches.
- [x] Add bounded Login/LoginTokens framing and parse the identity envelope with chain and JSON-depth limits.
- [x] Add PlayStatus, ServerToClientHandshake, ClientToServerHandshake, and Disconnect packet codecs.
- [x] Add golden byte fixtures based on versioned protocol schemas and independent raw-compression fixtures.
- [x] Document supported Bedrock protocol versions and distinguish codec coverage from retail-client compatibility.
- [ ] Generate the server handshake WebToken and verify the complete login sequence with a retail client; this is part of M4.

**Acceptance criteria**
- Codec round-trip tests pass for all supported primitive and packet types.
- Invalid lengths, truncated input, unknown IDs, and decompression bombs are rejected safely.
- Packet fixtures match the documented wire format for each supported protocol version.

### M3 — Server networking and connection lifecycle

**Status: Complete (pre-authentication transport and session runtime; authentication is M4)**

- [x] Integrate milkyway-network into the async server runtime.
- [x] Add listener configuration and Rust executable startup/shutdown controls.
- [x] Track transport, NetworkSettings, Login-pending, and disconnect transitions per connection.
- [x] Enforce connection caps, bounded incoming queues, login/idle deadlines, and per-session task ownership.
- [x] Add structured connection lifecycle logging without exposing tokens.
- [x] Stop accepts, close sessions, join tasks, and abort only after a bounded shutdown grace period.

**Acceptance criteria**
- The server accepts multiple concurrent transport connections.
- Each connection has isolated state and bounded resources.
- Shutdown closes listeners, sessions, tasks, and channels cleanly.
- The Rust server executable starts the runtime and handles process shutdown without an embedding host.

### M4 — Authentication and Bedrock login

**Priority: Blocked on retail-client validation and player-session integration**

- [ ] Implement the target version's login state machine using the completed packet codecs.
- [x] Verify the NetherNet GameServerToken against the official Mojang JWKS using RS256, strict issuer/audience/expiry checks, bounded HTTP responses, and periodic key refresh.
- [x] Bind the verified signaling identity to the Login identity envelope, including canonical HTTPS issuer, matching client public key, Xbox user ID, and display name.
- [x] Validate client-data JWT signatures with the verified client public key and enforce expiration/time claims.
- [x] Generate the ServerToClientHandshake WebToken and validate the ClientToServerHandshake response in authenticated-login integration tests.
- [ ] Confirm packet-encryption behavior for NetherNet with a retail client.
- [x] Implement version-aware resource-pack packet codecs and bounded no-pack negotiation; actual pack delivery remains pending.
- [x] Create and destroy bounded player sessions after authentication, reject duplicate XUIDs, and clean up sessions when their transport connection ends.
- [x] Handle invalid credentials, incompatible protocol versions, malformed initial packets, and timeouts with explicit disconnects; cancel pending sessions safely during shutdown.

**Acceptance criteria**
- A supported Bedrock client can complete authentication and reach the in-game state.
- Invalid or incomplete login flows fail with an appropriate disconnect reason.
- Sensitive tokens and identity data are never written to ordinary logs.



The authenticated-login integration test exercises identity binding, client-data JWT signature/time validation, the handshake packet exchange, and empty resource-pack negotiation with generated test credentials. This is not a retail-client compatibility test; the handshake and encryption items remain open until verified with a supported Bedrock client.

The first authoritative movement implementation covers ordinary walking, sprint acceleration, ground jumping, gravity, drag, and axis-separated collision against the current full-cube block model. It is not full Bedrock physics parity; partial collision shapes, auto-step, sneak-edge clipping, liquids, climbing, effects, knockback, gliding, and player-to-player movement replication remain pending.

### M5 — World and gameplay foundation

Implement in milkyway-world and milkyway-entity, integrating through the engine rather than coupling these crates to the network implementation.

- [x] Define validated world settings, dimensions, block/chunk coordinates, chunk columns, sub-chunks, and bounded paletted block-state storage.
- [x] Generate and serialize bounded 5×5 chunk areas around joining players and send them as Bedrock LevelChunk packets.
- [x] Accept and validate ClientCacheStatus before Login, including when it arrives in a separate batch.
- [x] Send version-specific ItemRegistry, CreativeContent, BiomeDefinitionList, and AvailableActorIdentifiers payloads captured from the matching Bedrock Dedicated Server builds for protocols 2225 and 2259.
- [x] Follow the initial world handshake order: receive RequestChunkRadius and StartLoadingScreen, send chunks and PlayerSpawn, then validate SetLocalPlayerAsInitialized and EndLoadingScreen.
- [x] Add a version-aware SetLocalPlayerAsInitialized codec and packet-registry descriptor; validate its full-width runtime entity ID.
- [ ] Verify the complete world-bootstrap sequence with retail Bedrock clients for each supported protocol version.
- [x] Stream newly visible chunks as players move, without retransmitting chunks that remain in the current view window.
- [x] Update the Bedrock chunk publisher position and bounded view radius as players cross chunk boundaries, allowing the client to discard chunks outside its active view.
- [x] Implement versioned, checksum-validated chunk persistence with atomic writes, bounded async reads, and world-integrated async load/save.
- [x] Implement deterministic flat terrain generation with validated, non-overlapping layers.
- [x] Define entity IDs, bounded entity registry, lifecycle transitions, transforms, and validated attributes.
- [x] Add world-backed player entity creation/removal with bounded entity registry and duplicate-XUID protection.
- [x] Implement server-side player movement validation, bounded displacement, world-border checks, and axis-separated block collision.
- [x] Decode bounded PlayerAuthInput movement fields for protocol 2225 and 2259; decode bounded block actions, item use, and item stack requests; reject vehicle payloads.
- [x] Simulate server-authoritative walking, sprint acceleration, jumping, gravity, drag, full-cube collision, and client position/velocity reconciliation.
- [ ] Extend movement physics to partial block shapes, auto-step, sneak-edge clipping, liquids, climbing, effects, knockback, and gliding.
- [x] Broadcast authoritative player movement to other players.
- [x] Keep authenticated player sessions alive after initial world entry and release entities on disconnect.
- [x] Implement server-validated block breaking with reach and bare-hand break-time checks, crack animation, and replication to other players.
- [x] Implement server-validated block placement from the held stack.
- [ ] Implement entity interaction.
- [x] Add a server-authoritative 36-slot player inventory with block pickup, stack moves, and hotbar selection.
- [ ] Add dropped item entities, tools, crafting, offhand and armour slots, held-item display for other players, and inventory persistence. Until tools exist, stone and cobblestone drop cobblestone when mined by hand.
- [x] Add a bounded deterministic tick scheduler; integrating it into the engine tick loop remains pending.

**Acceptance criteria**
- A logged-in player can spawn into a generated world.
- The client receives valid chunks and can move around.
- Basic block interaction works without corrupting world state.
- Chunk loading and entity updates do not block the network event loop.

### M6 — Kotlin plugin API

Implement the public API in modules/milkyway-api and the runtime/loader in a separate module when the implementation requires it.

- [ ] Define plugin metadata and lifecycle.
- [x] Implement plugin discovery, loading, enabling, disabling, and failure isolation.
- [x] Define event API and listener registration.
- [x] Define command API and command registration.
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

M1 transport, M2 protocol codecs, and M3 pre-authentication runtime are complete. M4 remains blocked on retail-client validation. M5 currently sends an initial bounded chunk area and keeps authenticated sessions alive, but movement input decoding and full client compatibility remain incomplete.

1. [x] Implement a fail-closed Mojang GameServerToken verifier using the official JWKS and bounded key refresh.
2. [x] Bind the verified NetherNet signaling identity to the Login identity envelope.
3. [x] Verify the client-data JWT with the authenticated P-384 client public key and validate required claims.
4. [x] Generate the ServerToClientHandshake WebToken and validate the ClientToServerHandshake transition in integration tests.
5. [ ] Confirm packet-encryption behavior over NetherNet with a retail client; DTLS already protects the transport.
6. [x] Send LoginSuccess only after every authentication and handshake check passes.
7. [ ] Add retail-client login tests and keep all token material out of ordinary logs.

## Definition of done

A task is done only when:
- Its implementation is complete, not merely scaffolded.
- Relevant unit and integration tests pass.
- Error paths, limits, and shutdown behavior are covered.
- Relevant unit and integration tests pass.
- Documentation and this roadmap reflect the actual implementation state.
- The work is committed as a new Conventional Commit without rewriting existing history.
