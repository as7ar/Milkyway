use std::fmt;

pub const RELIABLE_DATA_CHANNEL: &str = "ReliableDataChannel";
pub const UNRELIABLE_DATA_CHANNEL: &str = "UnreliableDataChannel";
pub const MAX_MESSAGE_SIZE: usize = 8 * 1024 * 1024;
pub const MAX_FRAGMENT_COUNT: usize = u8::MAX as usize + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataChannel {
    Reliable,
    Unreliable,
}

impl DataChannel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Reliable => RELIABLE_DATA_CHANNEL,
            Self::Unreliable => UNRELIABLE_DATA_CHANNEL,
        }
    }
}

/// Encodes one NetherNet message into SCTP data-channel frames.
///
/// `max_frame_payload` excludes NetherNet's one-byte fragment header.
pub fn encode_message(
    channel: DataChannel,
    payload: &[u8],
    max_frame_payload: usize,
) -> Result<Vec<Vec<u8>>, FrameError> {
    if max_frame_payload == 0 {
        return Err(FrameError::InvalidFramePayloadSize);
    }

    if payload.len() > MAX_MESSAGE_SIZE {
        return Err(FrameError::MessageTooLarge(payload.len()));
    }

    if payload.len() <= max_frame_payload {
        let mut frame = Vec::with_capacity(payload.len() + 1);
        frame.push(0);
        frame.extend_from_slice(payload);
        return Ok(vec![frame]);
    }

    if channel == DataChannel::Unreliable {
        return Err(FrameError::FragmentationUnsupported);
    }

    let fragment_count = payload.len().div_ceil(max_frame_payload);
    if fragment_count > MAX_FRAGMENT_COUNT {
        return Err(FrameError::TooManyFragments(fragment_count));
    }

    let mut frames = Vec::with_capacity(fragment_count);

    for (index, chunk) in payload.chunks(max_frame_payload).enumerate() {
        let remaining = fragment_count - index - 1;
        let mut frame = Vec::with_capacity(chunk.len() + 1);
        frame.push(remaining as u8);
        frame.extend_from_slice(chunk);
        frames.push(frame);
    }

    Ok(frames)
}

#[derive(Debug)]
pub struct NetherNetFrameDecoder {
    channel: DataChannel,
    pending: Option<PendingMessage>,
}

#[derive(Debug)]
struct PendingMessage {
    expected_remaining: u8,
    payload: Vec<u8>,
}

impl NetherNetFrameDecoder {
    pub const fn new(channel: DataChannel) -> Self {
        Self {
            channel,
            pending: None,
        }
    }

    /// Returns `None` while a reliable message is incomplete.
    pub fn decode(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>, FrameError> {
        let Some((&remaining, payload)) = frame.split_first() else {
            return Err(FrameError::MissingHeader);
        };

        if self.channel == DataChannel::Unreliable && remaining != 0 {
            return Err(FrameError::FragmentationUnsupported);
        }

        if payload.len() > MAX_MESSAGE_SIZE {
            return Err(FrameError::MessageTooLarge(payload.len()));
        }

        if remaining == 0 {
            let Some(mut pending) = self.pending.take() else {
                return Ok(Some(payload.to_vec()));
            };

            if pending.expected_remaining != 0 {
                return Err(FrameError::UnexpectedFragment {
                    expected: pending.expected_remaining,
                    actual: remaining,
                });
            }

            let message_size = pending.payload.len() + payload.len();
            if message_size > MAX_MESSAGE_SIZE {
                return Err(FrameError::MessageTooLarge(message_size));
            }

            pending.payload.extend_from_slice(payload);
            return Ok(Some(pending.payload));
        }

        if let Some(pending) = self.pending.as_ref() {
            if remaining != pending.expected_remaining {
                let expected = pending.expected_remaining;
                self.pending = None;
                return Err(FrameError::UnexpectedFragment {
                    expected,
                    actual: remaining,
                });
            }

            let message_size = pending.payload.len() + payload.len();
            if message_size > MAX_MESSAGE_SIZE {
                self.pending = None;
                return Err(FrameError::MessageTooLarge(message_size));
            }
        }

        match self.pending.as_mut() {
            Some(pending) => {
                pending.payload.extend_from_slice(payload);
                pending.expected_remaining = remaining - 1;
            }
            None => {
                self.pending = Some(PendingMessage {
                    expected_remaining: remaining - 1,
                    payload: payload.to_vec(),
                });
            }
        }

        Ok(None)
    }

    pub fn reset(&mut self) {
        self.pending = None;
    }

    pub fn is_reassembling(&self) -> bool {
        self.pending.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    MissingHeader,
    InvalidFramePayloadSize,
    FragmentationUnsupported,
    TooManyFragments(usize),
    MessageTooLarge(usize),
    UnexpectedFragment { expected: u8, actual: u8 },
}

impl fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader => formatter.write_str("NetherNet frame is missing its header"),
            Self::InvalidFramePayloadSize => formatter.write_str("maximum frame payload size must be greater than zero"),
            Self::FragmentationUnsupported => formatter.write_str("NetherNet fragmentation is only supported on the reliable data channel"),
            Self::TooManyFragments(count) => write!(formatter, "NetherNet message requires too many fragments: {count}"),
            Self::MessageTooLarge(size) => write!(formatter, "NetherNet message exceeds size limit: {size}"),
            Self::UnexpectedFragment { expected, actual } => write!(
                formatter,
                "unexpected NetherNet fragment header: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for FrameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_unfragmented_messages_with_zero_header() {
        let frames = encode_message(DataChannel::Reliable, b"hello", 16).unwrap();

        assert_eq!(frames, vec![vec![0, b'h', b'e', b'l', b'l', b'o']]);
    }

    #[test]
    fn fragments_and_reassembles_reliable_messages() {
        let payload = b"abcdefgh";
        let frames = encode_message(DataChannel::Reliable, payload, 3).unwrap();

        assert_eq!(frames.iter().map(|frame| frame[0]).collect::<Vec<_>>(), [2, 1, 0]);

        let mut decoder = NetherNetFrameDecoder::new(DataChannel::Reliable);
        assert_eq!(decoder.decode(&frames[0]).unwrap(), None);
        assert_eq!(decoder.decode(&frames[1]).unwrap(), None);
        assert_eq!(decoder.decode(&frames[2]).unwrap(), Some(payload.to_vec()));
        assert!(!decoder.is_reassembling());
    }

    #[test]
    fn rejects_fragmentation_on_unreliable_channel() {
        assert_eq!(
            encode_message(DataChannel::Unreliable, b"too large", 2),
            Err(FrameError::FragmentationUnsupported)
        );

        let mut decoder = NetherNetFrameDecoder::new(DataChannel::Unreliable);
        assert_eq!(
            decoder.decode(&[1, b'a']),
            Err(FrameError::FragmentationUnsupported)
        );
    }

    #[test]
    fn rejects_out_of_order_fragments() {
        let mut decoder = NetherNetFrameDecoder::new(DataChannel::Reliable);
        decoder.decode(&[2, b'a']).unwrap();

        assert_eq!(
            decoder.decode(&[0, b'b']),
            Err(FrameError::UnexpectedFragment {
                expected: 1,
                actual: 0
            })
        );
        assert!(!decoder.is_reassembling());
    }

    #[test]
    fn rejects_empty_frames() {
        let mut decoder = NetherNetFrameDecoder::new(DataChannel::Reliable);

        assert_eq!(decoder.decode(&[]), Err(FrameError::MissingHeader));
    }

    #[test]
    fn rejects_zero_frame_payload_limit() {
        assert_eq!(
            encode_message(DataChannel::Reliable, b"x", 0),
            Err(FrameError::InvalidFramePayloadSize)
        );
    }

    #[test]
    fn allows_empty_messages() {
        let frames = encode_message(DataChannel::Unreliable, b"", 1).unwrap();
        let mut decoder = NetherNetFrameDecoder::new(DataChannel::Unreliable);

        assert_eq!(frames, vec![vec![0]]);
        assert_eq!(decoder.decode(&frames[0]).unwrap(), Some(Vec::new()));
    }
}
