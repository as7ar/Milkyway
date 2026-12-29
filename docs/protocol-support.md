# Bedrock protocol support

MilkyWay's protocol crate currently implements bounded wire codecs for these protocol versions:

| Bedrock version | Protocol number | Status |
|---|---:|---|
| 1.26.60 | 2225 | Packet codec coverage |
| 1.26.70 | 2259 | Packet codec coverage |

**Important:** codec coverage does not mean a retail Bedrock client can complete authentication or join a world. End-to-end login compatibility remains part of M4 and requires retail-client verification.

## Implemented packet codecs

| Packet | ID | Direction | Notes |
|---|---:|---|---|
| Login | 1 | Client → Server | Big-endian protocol number and bounded encapsulated LoginTokens |
| PlayStatus | 2 | Server → Client | Big-endian status |
| ServerToClientHandshake | 3 | Server → Client | Bounded WebToken string |
| ClientToServerHandshake | 4 | Client → Server | Empty payload |
| Disconnect | 5 | Server → Client | ZigZag VarInt reason and conditional messages |
| NetworkSettings | 143 | Server → Client | Version-aware SCTP recovery profile |
| RequestNetworkSettings | 193 | Client → Server | Big-endian client protocol number |

The LoginTokens envelope contains two little-endian length-prefixed strings: identity and client. The identity JSON parser bounds certificate-chain length and rejects nesting deeper than 64 levels. Cryptographic verification and identity binding are implemented in M4, not in the packet codec.

## NetherNet batch framing

NetherNet data-channel payloads do not use the RakNet-only 0xFE game-packet marker.

Before compression negotiation, the data-channel payload is the raw Bedrock batch. After NetworkSettings, each batch begins with one algorithm byte:

| Byte | Meaning |
|---:|---|
| 0x00 | Raw DEFLATE |
| 0x01 | Snappy raw block |
| 0xFF | Uncompressed batch |

The negotiated threshold is applied to the uncompressed batch size. A zero threshold disables compression while retaining the negotiated framing byte. Compressed input and decompressed output are bounded by MAX_BATCH_SIZE; Snappy's declared output length is checked before allocation, and DEFLATE decoding rejects trailing compressed bytes.

## Verification

The Rust workspace tests cover primitive codecs, packet fixtures, protocol-version differences, malformed/truncated input, compression round trips, invalid algorithm identifiers, oversized payloads, and decompression-bomb limits. NetherNet integration tests cover local peer connections, both data channels, fragmentation, connection caps, authentication rejection, cancellation, disconnects, and shutdown cleanup.

The selected NetherNet adapter's upstream retail-client evidence does not constitute an end-to-end MilkyWay login test.
