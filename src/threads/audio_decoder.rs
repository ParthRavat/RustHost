//! Audio Decoder Thread
//!
//! AAC decoding using FFmpeg and audio output via SDL2.

use anyhow::Result;
use crossbeam_channel::Receiver;
use log::{debug, error, info, trace, warn};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::protocol::{ConfigType, Packet};
use crate::AppState;

/// Audio decoder state
struct AudioDecoderState {
    /// Cached AAC AudioSpecificConfig
    aac_config: Option<Vec<u8>>,
    /// Whether decoder is initialized
    initialized: bool,
    /// Frame counter
    frame_count: u64,
}

impl AudioDecoderState {
    fn new() -> Self {
        AudioDecoderState {
            aac_config: None,
            initialized: false,
            frame_count: 0,
        }
    }
}

/// Main entry point for audio decoder thread
pub fn run(state: Arc<AppState>, audio_rx: Receiver<Packet>) -> Result<()> {
    info!("Audio decoder started");

    let mut decoder_state = AudioDecoderState::new();
    let mut decoder: Option<ffmpeg_next::decoder::Audio> = None;

    while state.running.load(Ordering::SeqCst) {
        match audio_rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(packet) => {
                match packet {
                    Packet::Config(ConfigType::AudioAac, data) => {
                        debug!("Received AAC config: {} bytes", data.len());
                        decoder_state.aac_config = Some(data);
                        
                        if !decoder_state.initialized {
                            match init_decoder(&decoder_state) {
                                Ok(dec) => {
                                    decoder = Some(dec);
                                    decoder_state.initialized = true;
                                    info!("Audio decoder initialized");
                                }
                                Err(e) => {
                                    error!("Failed to init audio decoder: {}", e);
                                }
                            }
                        }
                    }

                    Packet::Audio(aac_data) => {
                        if let Some(ref mut dec) = decoder {
                            match decode_frame(dec, &aac_data) {
                                Ok(Some(_frame)) => {
                                    decoder_state.frame_count += 1;
                                    if decoder_state.frame_count % 100 == 0 {
                                        debug!("Decoded {} audio frames", decoder_state.frame_count);
                                    }
                                    // TODO: Send PCM to audio output
                                }
                                Ok(None) => {
                                    // Frame not ready yet
                                }
                                Err(e) => {
                                    trace!("Audio decode error: {}", e);
                                }
                            }
                        } else {
                            trace!("Audio decoder not initialized, dropping frame");
                        }
                    }

                    _ => {}
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                // No data, continue
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                info!("Audio channel disconnected");
                break;
            }
        }
    }

    info!("Audio decoder stopped, decoded {} frames", decoder_state.frame_count);
    Ok(())
}

/// Initialize AAC decoder with AudioSpecificConfig
fn init_decoder(state: &AudioDecoderState) -> Result<ffmpeg_next::decoder::Audio> {
    let codec = ffmpeg_next::decoder::find(ffmpeg_next::codec::Id::AAC)
        .ok_or_else(|| anyhow::anyhow!("AAC codec not found"))?;

    let mut context = ffmpeg_next::codec::context::Context::new_with_codec(codec);

    // Set extradata (AudioSpecificConfig)
    if let Some(config) = &state.aac_config {
        unsafe {
            let extradata = config.clone();
            (*context.as_mut_ptr()).extradata = extradata.as_ptr() as *mut u8;
            (*context.as_mut_ptr()).extradata_size = extradata.len() as i32;
            std::mem::forget(extradata);
        }
    }

    // Set expected audio parameters (from Android: 48kHz stereo)
    unsafe {
        (*context.as_mut_ptr()).sample_rate = 48000;
        (*context.as_mut_ptr()).ch_layout.nb_channels = 2;
    }

    let decoder = context.decoder().audio()?;
    Ok(decoder)
}

/// Decode a single AAC frame
fn decode_frame(
    decoder: &mut ffmpeg_next::decoder::Audio,
    aac_data: &[u8],
) -> Result<Option<ffmpeg_next::frame::Audio>> {
    // Create packet with AAC data
    let mut packet = ffmpeg_next::packet::Packet::new(aac_data.len());
    packet.data_mut().unwrap().copy_from_slice(aac_data);

    // Send to decoder
    decoder.send_packet(&packet)?;

    // Try to receive decoded frame
    let mut frame = ffmpeg_next::frame::Audio::empty();
    match decoder.receive_frame(&mut frame) {
        Ok(()) => Ok(Some(frame)),
        Err(ffmpeg_next::Error::Other { errno }) if errno == ffmpeg_next::error::EAGAIN => {
            // Need more data
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}
