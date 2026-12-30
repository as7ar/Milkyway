# Bedrock registry payloads

These versioned packet payloads are captured from the matching Mojang Bedrock Dedicated Server builds by the `@jsprismarine/bedrock-data` project.

| Protocol | Bedrock version | Dedicated Server build |
| --- | --- | --- |
| 2225 | 1.26.60 | 1.26.60.6 |
| 2259 | 1.26.70 | 1.26.70.3 |

Upstream repository: https://github.com/JSPrismarine/JSPrismarine  
Upstream revision: `985da8f07cbbe31ad392f562f5357f84c6737299`  
Upstream data package: `packages/bedrock-data/src/jsp/v<protocol>/wire/`  
Upstream package license: MIT OR MPL-2.0. The MIT license text is included beside these payloads.

Each file contains the packet payload bytes only. MilkyWay adds the Bedrock packet header, batch framing, and negotiated compression at runtime.

| Packet ID | Packet |
| ---: | --- |
| 162 | ItemRegistry |
| 145 | CreativeContent |
| 122 | BiomeDefinitionList |
| 119 | AvailableActorIdentifiers |

The captures are version-specific. Do not reuse a payload across protocol versions without verifying it against that version's server.

## Pre-StartGame payloads

`common/voxel_shapes.bin` and `common/jigsaw_structure_data.bin` are sent before StartGame and are identical for protocols 2225 and 2259. The voxel shapes come from [Dragonfly](https://github.com/df-mc/dragonfly) `server/world/voxel_shapes.nbt` (MIT, license included), encoded with gophertunnel.

CreativeContent is currently sent empty because the captured payload refers to sequential block runtime IDs, while the server uses block network hashes.
