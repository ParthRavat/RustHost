//! Binary protocol packet definitions matching Android implementation

use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};
use std::io::{self, Cursor, Read, Write};
use thiserror::Error;

// =============================================================================
// Protocol Constants
// =============================================================================

/// Packet type: H.264 encoded video frames
pub const PACKET_TYPE_VIDEO: u8 = 0x01;
/// Packet type: AAC encoded audio frames
pub const PACKET_TYPE_AUDIO: u8 = 0x02;
/// Packet type: Codec configuration (SPS/PPS/AAC)
pub const PACKET_TYPE_CONFIG: u8 = 0x03;
/// Packet type: Keep-alive heartbeat
pub const PACKET_TYPE_HEARTBEAT: u8 = 0x04;
/// Packet type: Authentication challenge (Android → PC)
pub const PACKET_TYPE_AUTH_CHALLENGE: u8 = 0x10;
/// Packet type: Authentication response (PC → Android)
pub const PACKET_TYPE_AUTH_RESPONSE: u8 = 0x11;
/// Packet type: Authentication success
pub const PACKET_TYPE_AUTH_SUCCESS: u8 = 0x12;
/// Packet type: Authentication failure
pub const PACKET_TYPE_AUTH_FAIL: u8 = 0x13;

/// Config subtype: H.264 Sequence Parameter Set
pub const CONFIG_VIDEO_SPS: u8 = 0x01;
/// Config subtype: H.264 Picture Parameter Set
pub const CONFIG_VIDEO_PPS: u8 = 0x02;
/// Config subtype: AAC AudioSpecificConfig
pub const CONFIG_AUDIO_AAC: u8 = 0x03;

/// Header type field size (1 byte)
pub const HEADER_TYPE_SIZE: usize = 1;
/// Header length field size (4 bytes, big-endian)
pub const HEADER_LENGTH_SIZE: usize = 4;
/// Total header size (5 bytes)
pub const HEADER_TOTAL_SIZE: usize = HEADER_TYPE_SIZE + HEADER_LENGTH_SIZE;
/// Maximum payload size (64KB)
pub const MAX_PAYLOAD_SIZE: usize = 65536;
/// USB read timeout in milliseconds
pub const USB_TIMEOUT_MS: u64 = 500;
/// USB buffer size
pub const USB_BUFFER_SIZE: usize = 65536;

/// Authentication challenge size (32 bytes)
pub const AUTH_CHALLENGE_SIZE: usize = 32;
/// Authentication signature size (64 bytes)
pub const AUTH_SIGNATURE_SIZE: usize = 64;
/// Authentication timeout in milliseconds
pub const AUTH_TIMEOUT_MS: u64 = 5000;

// =============================================================================
// Error Types
// =============================================================================

#[derive(Error, Debug)]
pub enum ProtocolError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),

    #[error("Invalid packet type: {0}")]
    InvalidPacketType(u8),

    #[error("Invalid config subtype: {0}")]
    InvalidConfigSubtype(u8),

    #[error("Payload too large: {0} bytes (max: {MAX_PAYLOAD_SIZE})")]
    PayloadTooLarge(usize),

    #[error("Incomplete header: expected {HEADER_TOTAL_SIZE} bytes, got {0}")]
    IncompleteHeader(usize),

    #[error("Incomplete payload: expected {0} bytes, got {1}")]
    IncompletePayload(usize, usize),
}

// =============================================================================
// Packet Types
// =============================================================================

/// Configuration data subtype
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigType {
    /// H.264 Sequence Parameter Set
    VideoSps,
    /// H.264 Picture Parameter Set
    VideoPps,
    /// AAC AudioSpecificConfig
    AudioAac,
}

impl ConfigType {
    /// Parse config subtype from byte
    pub fn from_byte(b: u8) -> Result<Self, ProtocolError> {
        match b {
            CONFIG_VIDEO_SPS => Ok(ConfigType::VideoSps),
            CONFIG_VIDEO_PPS => Ok(ConfigType::VideoPps),
            CONFIG_AUDIO_AAC => Ok(ConfigType::AudioAac),
            _ => Err(ProtocolError::InvalidConfigSubtype(b)),
        }
    }

    /// Convert to byte
    pub fn to_byte(&self) -> u8 {
        match self {
            ConfigType::VideoSps => CONFIG_VIDEO_SPS,
            ConfigType::VideoPps => CONFIG_VIDEO_PPS,
            ConfigType::AudioAac => CONFIG_AUDIO_AAC,
        }
    }
}

/// Parsed packet from the stream
#[derive(Debug, Clone)]
pub enum Packet {
    /// H.264 encoded video frame (NAL units)
    Video(Vec<u8>),
    /// AAC encoded audio frame
    Audio(Vec<u8>),
    /// Codec configuration data
    Config(ConfigType, Vec<u8>),
    /// Keep-alive heartbeat
    Heartbeat,
    /// Authentication challenge (32 bytes)
    AuthChallenge(Vec<u8>),
    /// Authentication response (64-byte signature)
    AuthResponse(Vec<u8>),
    /// Authentication success
    AuthSuccess,
    /// Authentication failure
    AuthFail,
}

impl Packet {
    /// Get the packet type byte
    pub fn packet_type(&self) -> u8 {
        match self {
            Packet::Video(_) => PACKET_TYPE_VIDEO,
            Packet::Audio(_) => PACKET_TYPE_AUDIO,
            Packet::Config(_, _) => PACKET_TYPE_CONFIG,
            Packet::Heartbeat => PACKET_TYPE_HEARTBEAT,
            Packet::AuthChallenge(_) => PACKET_TYPE_AUTH_CHALLENGE,
            Packet::AuthResponse(_) => PACKET_TYPE_AUTH_RESPONSE,
            Packet::AuthSuccess => PACKET_TYPE_AUTH_SUCCESS,
            Packet::AuthFail => PACKET_TYPE_AUTH_FAIL,
        }
    }
}

// =============================================================================
// Packet Header
// =============================================================================

/// Packet header: [Type: 1 byte] + [Length: 4 bytes BE]
#[derive(Debug, Clone, Copy)]
pub struct PacketHeader {
    pub packet_type: u8,
    pub length: u32,
}

impl PacketHeader {
    /// Parse header from 5-byte buffer
    pub fn from_bytes(data: &[u8]) -> Result<Self, ProtocolError> {
        if data.len() < HEADER_TOTAL_SIZE {
            return Err(ProtocolError::IncompleteHeader(data.len()));
        }

        let packet_type = data[0];
        let mut cursor = Cursor::new(&data[1..5]);
        let length = cursor.read_u32::<BigEndian>()?;

        Ok(PacketHeader { packet_type, length })
    }

    /// Write header to buffer
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<(), ProtocolError> {
        writer.write_u8(self.packet_type)?;
        writer.write_u32::<BigEndian>(self.length)?;
        Ok(())
    }
}

// =============================================================================
// Packet Parsing
// =============================================================================

/// Parse a complete packet from header + payload
pub fn parse_packet(header: PacketHeader, payload: &[u8]) -> Result<Packet, ProtocolError> {
    match header.packet_type {
        PACKET_TYPE_VIDEO => Ok(Packet::Video(payload.to_vec())),

        PACKET_TYPE_AUDIO => Ok(Packet::Audio(payload.to_vec())),

        PACKET_TYPE_CONFIG => {
            if payload.is_empty() {
                return Err(ProtocolError::IncompletePayload(1, 0));
            }
            let config_type = ConfigType::from_byte(payload[0])?;
            Ok(Packet::Config(config_type, payload[1..].to_vec()))
        }

        PACKET_TYPE_HEARTBEAT => Ok(Packet::Heartbeat),

        PACKET_TYPE_AUTH_CHALLENGE => Ok(Packet::AuthChallenge(payload.to_vec())),

        PACKET_TYPE_AUTH_RESPONSE => Ok(Packet::AuthResponse(payload.to_vec())),

        PACKET_TYPE_AUTH_SUCCESS => Ok(Packet::AuthSuccess),

        PACKET_TYPE_AUTH_FAIL => Ok(Packet::AuthFail),

        _ => Err(ProtocolError::InvalidPacketType(header.packet_type)),
    }
}

/// Build an authentication response packet
pub fn build_auth_response(signature: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if signature.len() != AUTH_SIGNATURE_SIZE {
        return Err(ProtocolError::PayloadTooLarge(signature.len()));
    }

    let header = PacketHeader {
        packet_type: PACKET_TYPE_AUTH_RESPONSE,
        length: AUTH_SIGNATURE_SIZE as u32,
    };

    let mut buffer = Vec::with_capacity(HEADER_TOTAL_SIZE + AUTH_SIGNATURE_SIZE);
    header.write_to(&mut buffer)?;
    buffer.extend_from_slice(signature);

    Ok(buffer)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_header_parsing() {
        // Type: 0x01 (video), Length: 1000 (0x000003E8)
        let data = [0x01, 0x00, 0x00, 0x03, 0xE8];
        let header = PacketHeader::from_bytes(&data).unwrap();
        assert_eq!(header.packet_type, PACKET_TYPE_VIDEO);
        assert_eq!(header.length, 1000);
    }

    #[test]
    fn test_header_incomplete() {
        let data = [0x01, 0x00, 0x00];
        let result = PacketHeader::from_bytes(&data);
        assert!(matches!(result, Err(ProtocolError::IncompleteHeader(_))));
    }

    #[test]
    fn test_config_type_parsing() {
        assert_eq!(ConfigType::from_byte(0x01).unwrap(), ConfigType::VideoSps);
        assert_eq!(ConfigType::from_byte(0x02).unwrap(), ConfigType::VideoPps);
        assert_eq!(ConfigType::from_byte(0x03).unwrap(), ConfigType::AudioAac);
        assert!(ConfigType::from_byte(0xFF).is_err());
    }

    #[test]
    fn test_video_packet_parsing() {
        let header = PacketHeader {
            packet_type: PACKET_TYPE_VIDEO,
            length: 5,
        };
        let payload = vec![0x00, 0x00, 0x00, 0x01, 0x67]; // NAL start code + SPS
        let packet = parse_packet(header, &payload).unwrap();
        assert!(matches!(packet, Packet::Video(_)));
    }

    #[test]
    fn test_auth_response_building() {
        let signature = [0u8; AUTH_SIGNATURE_SIZE];
        let packet = build_auth_response(&signature).unwrap();
        assert_eq!(packet.len(), HEADER_TOTAL_SIZE + AUTH_SIGNATURE_SIZE);
        assert_eq!(packet[0], PACKET_TYPE_AUTH_RESPONSE);
    }
}
