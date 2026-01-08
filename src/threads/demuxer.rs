//! Demuxer Thread
//!
//! Parses the binary protocol and routes packets to appropriate decoders.

use anyhow::Result;
use crossbeam_channel::{Receiver, Sender};
use log::{debug, error, info, trace, warn};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::protocol::{
    parse_packet, ConfigType, Packet, PacketHeader,
    HEADER_TOTAL_SIZE, MAX_PAYLOAD_SIZE, PACKET_TYPE_CONFIG,
};
use crate::AppState;

/// Demuxer state for handling partial packets
struct DemuxerState {
    /// Buffer for accumulating data
    buffer: Vec<u8>,
    /// Current parsing state
    parse_state: ParseState,
    /// SPS data (cached for video decoder)
    sps: Option<Vec<u8>>,
    /// PPS data (cached for video decoder)
    pps: Option<Vec<u8>>,
    /// AAC config (cached for audio decoder)
    aac_config: Option<Vec<u8>>,
}

#[derive(Debug)]
enum ParseState {
    /// Waiting for header
    WaitingForHeader,
    /// Have header, waiting for payload
    WaitingForPayload(PacketHeader),
}

impl DemuxerState {
    fn new() -> Self {
        DemuxerState {
            buffer: Vec::with_capacity(MAX_PAYLOAD_SIZE * 2),
            parse_state: ParseState::WaitingForHeader,
            sps: None,
            pps: None,
            aac_config: None,
        }
    }
}

/// Main entry point for demuxer thread
pub fn run(
    state: Arc<AppState>,
    raw_rx: Receiver<Vec<u8>>,
    video_tx: Sender<Packet>,
    audio_tx: Sender<Packet>,
) -> Result<()> {
    info!("Demuxer started");

    let mut demux_state = DemuxerState::new();

    while state.running.load(Ordering::SeqCst) {
        // Receive raw data from USB worker
        match raw_rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(data) => {
                // Append to buffer
                demux_state.buffer.extend_from_slice(&data);

                // Process all complete packets
                process_buffer(&mut demux_state, &video_tx, &audio_tx)?;
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                // No data, continue
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                info!("USB channel disconnected");
                break;
            }
        }
    }

    info!("Demuxer stopped");
    Ok(())
}

/// Process all complete packets in the buffer
fn process_buffer(
    state: &mut DemuxerState,
    video_tx: &Sender<Packet>,
    audio_tx: &Sender<Packet>,
) -> Result<()> {
    loop {
        match &state.parse_state {
            ParseState::WaitingForHeader => {
                if state.buffer.len() < HEADER_TOTAL_SIZE {
                    // Need more data
                    return Ok(());
                }

                // Parse header
                let header = PacketHeader::from_bytes(&state.buffer[..HEADER_TOTAL_SIZE])?;

                // Validate payload length
                if header.length as usize > MAX_PAYLOAD_SIZE {
                    warn!("Payload too large: {} bytes, resetting", header.length);
                    state.buffer.clear();
                    return Ok(());
                }

                // Remove header from buffer
                state.buffer.drain(..HEADER_TOTAL_SIZE);
                state.parse_state = ParseState::WaitingForPayload(header);
            }

            ParseState::WaitingForPayload(header) => {
                let payload_len = header.length as usize;

                if state.buffer.len() < payload_len {
                    // Need more data
                    return Ok(());
                }

                // Extract payload
                let payload: Vec<u8> = state.buffer.drain(..payload_len).collect();

                // Parse packet
                let header_copy = *header;
                state.parse_state = ParseState::WaitingForHeader;

                match parse_packet(header_copy, &payload) {
                    Ok(packet) => {
                        dispatch_packet(state, packet, video_tx, audio_tx)?;
                    }
                    Err(e) => {
                        warn!("Failed to parse packet: {}", e);
                    }
                }
            }
        }
    }
}

/// Dispatch packet to appropriate decoder
fn dispatch_packet(
    state: &mut DemuxerState,
    packet: Packet,
    video_tx: &Sender<Packet>,
    audio_tx: &Sender<Packet>,
) -> Result<()> {
    match &packet {
        Packet::Video(data) => {
            trace!("Video frame: {} bytes", data.len());

            // If we have cached SPS/PPS, send them first
            if let (Some(sps), Some(pps)) = (state.sps.take(), state.pps.take()) {
                debug!("Sending cached SPS/PPS before video frame");
                let _ = video_tx.send(Packet::Config(ConfigType::VideoSps, sps));
                let _ = video_tx.send(Packet::Config(ConfigType::VideoPps, pps));
            }

            if video_tx.send(packet).is_err() {
                warn!("Video channel closed");
            }
        }

        Packet::Audio(data) => {
            trace!("Audio frame: {} bytes", data.len());

            // Send cached AAC config first if available
            if let Some(config) = state.aac_config.take() {
                debug!("Sending cached AAC config before audio frame");
                let _ = audio_tx.send(Packet::Config(ConfigType::AudioAac, config));
            }

            if audio_tx.send(packet).is_err() {
                warn!("Audio channel closed");
            }
        }

        Packet::Config(config_type, data) => {
            debug!("Config packet: {:?}, {} bytes", config_type, data.len());

            match config_type {
                ConfigType::VideoSps => {
                    state.sps = Some(data.clone());
                    let _ = video_tx.send(packet);
                }
                ConfigType::VideoPps => {
                    state.pps = Some(data.clone());
                    let _ = video_tx.send(packet);
                }
                ConfigType::AudioAac => {
                    state.aac_config = Some(data.clone());
                    let _ = audio_tx.send(packet);
                }
            }
        }

        Packet::Heartbeat => {
            trace!("Heartbeat received");
        }

        Packet::AuthChallenge(_) | Packet::AuthResponse(_) | Packet::AuthSuccess | Packet::AuthFail => {
            // Auth packets should be handled by USB worker, not demuxer
            warn!("Unexpected auth packet in stream");
        }
    }

    Ok(())
}
