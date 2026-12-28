mod batch;
mod binary;
mod packet;
mod packets;
mod version;

pub use batch::{BatchError, BedrockBatch, BedrockPacket, GAME_PACKET_MARKER, MAX_BATCH_SIZE};
pub use packets::{NetworkSettingsPacket, PacketCompressionAlgorithm, RequestNetworkSettingsPacket, SctpRecoveryProfile};
pub use packet::{
    BedrockPacketCodec, PacketDescriptor, PacketDirection, PacketRegistry,
    NETWORK_SETTINGS_PACKET_ID, REQUEST_NETWORK_SETTINGS_PACKET_ID,
};
pub use version::ProtocolVersion;
pub use binary::{
    CodecError, Reader, Result as CodecResult, Writer, DEFAULT_MAX_BUFFER_SIZE,
    DEFAULT_MAX_STRING_SIZE,
};
