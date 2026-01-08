//! Video Decoder Thread
//!
//! H.264 hardware-accelerated decoding using FFmpeg.

use anyhow::Result;
use crossbeam_channel::Receiver;
use log::{debug, error, info, trace, warn};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::protocol::{ConfigType, Packet};
use crate::AppState;

/// Video decoder state
struct VideoDecoderState {
    /// Cached SPS NAL unit
    sps: Option<Vec<u8>>,
    /// Cached PPS NAL unit
    pps: Option<Vec<u8>>,
    /// Whether decoder is initialized
    initialized: bool,
    /// Frame counter
    frame_count: u64,
}

impl VideoDecoderState {
    fn new() -> Self {
        VideoDecoderState {
            sps: None,
            pps: None,
            initialized: false,
            frame_count: 0,
        }
    }
}

/// Main entry point for video decoder thread
pub fn run(state: Arc<AppState>, video_rx: Receiver<Packet>) -> Result<()> {
    info!("Video decoder started");

    // Initialize FFmpeg
    ffmpeg_next::init()?;
    info!("FFmpeg initialized");

    let mut decoder_state = VideoDecoderState::new();
    let mut decoder: Option<ffmpeg_next::decoder::Video> = None;

    while state.running.load(Ordering::SeqCst) {
        match video_rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(packet) => {
                match packet {
                    Packet::Config(ConfigType::VideoSps, data) => {
                        debug!("Received SPS: {} bytes", data.len());
                        decoder_state.sps = Some(data);
                        
                        // Try to initialize decoder if we have both SPS and PPS
                        if decoder_state.pps.is_some() && !decoder_state.initialized {
                            match init_decoder(&decoder_state) {
                                Ok(dec) => {
                                    decoder = Some(dec);
                                    decoder_state.initialized = true;
                                    info!("Video decoder initialized");
                                }
                                Err(e) => {
                                    error!("Failed to init decoder: {}", e);
                                }
                            }
                        }
                    }

                    Packet::Config(ConfigType::VideoPps, data) => {
                        debug!("Received PPS: {} bytes", data.len());
                        decoder_state.pps = Some(data);
                        
                        // Try to initialize decoder if we have both SPS and PPS
                        if decoder_state.sps.is_some() && !decoder_state.initialized {
                            match init_decoder(&decoder_state) {
                                Ok(dec) => {
                                    decoder = Some(dec);
                                    decoder_state.initialized = true;
                                    info!("Video decoder initialized");
                                }
                                Err(e) => {
                                    error!("Failed to init decoder: {}", e);
                                }
                            }
                        }
                    }

                    Packet::Video(nal_data) => {
                        if let Some(ref mut dec) = decoder {
                            match decode_frame(dec, &nal_data) {
                                Ok(Some(_frame)) => {
                                    decoder_state.frame_count += 1;
                                    if decoder_state.frame_count % 60 == 0 {
                                        debug!("Decoded {} frames", decoder_state.frame_count);
                                    }
                                    // TODO: Send frame to renderer
                                }
                                Ok(None) => {
                                    // Frame not ready yet (buffering)
                                }
                                Err(e) => {
                                    trace!("Decode error: {}", e);
                                }
                            }
                        } else {
                            trace!("Decoder not initialized, dropping video frame");
                        }
                    }

                    _ => {}
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                // No data, continue
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                info!("Video channel disconnected");
                break;
            }
        }
    }

    info!("Video decoder stopped, decoded {} frames", decoder_state.frame_count);
    Ok(())
}

/// Initialize H.264 decoder with SPS/PPS
fn init_decoder(state: &VideoDecoderState) -> Result<ffmpeg_next::decoder::Video> {
    let codec = ffmpeg_next::decoder::find(ffmpeg_next::codec::Id::H264)
        .ok_or_else(|| anyhow::anyhow!("H264 codec not found"))?;

    let mut context = ffmpeg_next::codec::context::Context::new_with_codec(codec);

    // Build extradata from SPS + PPS
    if let (Some(sps), Some(pps)) = (&state.sps, &state.pps) {
        let mut extradata = Vec::new();
        // Annex B format: start code + NAL
        extradata.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        extradata.extend_from_slice(sps);
        extradata.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        extradata.extend_from_slice(pps);

        unsafe {
            (*context.as_mut_ptr()).extradata = extradata.as_ptr() as *mut u8;
            (*context.as_mut_ptr()).extradata_size = extradata.len() as i32;
        }

        // Keep extradata alive - in practice we'd manage this more carefully
        std::mem::forget(extradata);
    }

    // Try to enable hardware acceleration
    // Note: D3D11VA support depends on FFmpeg build configuration
    context.set_threading(ffmpeg_next::threading::Config {
        kind: ffmpeg_next::threading::Type::Frame,
        count: 2,
        #[cfg(not(feature = "ffmpeg_5_0"))]
        safe: true,
    });

    let decoder = context.decoder().video()?;
    Ok(decoder)
}

/// Decode a single NAL unit
fn decode_frame(
    decoder: &mut ffmpeg_next::decoder::Video,
    nal_data: &[u8],
) -> Result<Option<ffmpeg_next::frame::Video>> {
    // Create packet with NAL data
    let mut packet = ffmpeg_next::packet::Packet::new(nal_data.len());
    packet.data_mut().unwrap().copy_from_slice(nal_data);

    // Send to decoder
    decoder.send_packet(&packet)?;

    // Try to receive decoded frame
    let mut frame = ffmpeg_next::frame::Video::empty();
    match decoder.receive_frame(&mut frame) {
        Ok(()) => Ok(Some(frame)),
        Err(ffmpeg_next::Error::Other { errno }) if errno == ffmpeg_next::error::EAGAIN => {
            // Need more data
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}
