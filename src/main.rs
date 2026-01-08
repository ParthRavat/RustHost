//! Wolfkrypt Host - Screen Mirror Application
//!
//! Entry point for the Rust host application that receives
//! and displays screen mirror streams from Android devices.

mod crypto;
mod protocol;
mod threads;
mod ui;

use anyhow::Result;
use crossbeam_channel::{bounded, Receiver, Sender};
use log::{error, info};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use protocol::Packet;

/// Channel capacity for inter-thread communication
const CHANNEL_CAPACITY: usize = 32;

/// Application state shared between threads
pub struct AppState {
    /// Flag to signal all threads to stop
    pub running: AtomicBool,
    /// Path to Ed25519 private key
    pub private_key_path: String,
}

fn main() -> Result<()> {
    // Initialize logging
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info")
    ).init();

    info!("Wolfkrypt Host starting...");

    // Shared state
    let state = Arc::new(AppState {
        running: AtomicBool::new(true),
        private_key_path: "assets/private_key.pem".to_string(),
    });

    // Create channels for inter-thread communication
    // USB → Demuxer: raw packets
    let (raw_tx, raw_rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = bounded(CHANNEL_CAPACITY);

    // Demuxer → Video Decoder: H.264 NAL units
    let (video_tx, video_rx): (Sender<Packet>, Receiver<Packet>) = bounded(CHANNEL_CAPACITY);

    // Demuxer → Audio Decoder: AAC frames
    let (audio_tx, audio_rx): (Sender<Packet>, Receiver<Packet>) = bounded(CHANNEL_CAPACITY);

    // Clone state for threads
    let usb_state = Arc::clone(&state);
    let demux_state = Arc::clone(&state);
    let video_state = Arc::clone(&state);
    let audio_state = Arc::clone(&state);

    // Spawn USB worker thread
    let usb_handle = thread::Builder::new()
        .name("usb-worker".to_string())
        .spawn(move || {
            if let Err(e) = threads::usb_worker::run(usb_state, raw_tx) {
                error!("USB worker error: {}", e);
            }
        })?;

    // Spawn Demuxer thread
    let demux_handle = thread::Builder::new()
        .name("demuxer".to_string())
        .spawn(move || {
            if let Err(e) = threads::demuxer::run(demux_state, raw_rx, video_tx, audio_tx) {
                error!("Demuxer error: {}", e);
            }
        })?;

    // Spawn Video decoder thread
    let video_handle = thread::Builder::new()
        .name("video-decoder".to_string())
        .spawn(move || {
            if let Err(e) = threads::video_decoder::run(video_state, video_rx) {
                error!("Video decoder error: {}", e);
            }
        })?;

    // Spawn Audio decoder thread
    let audio_handle = thread::Builder::new()
        .name("audio-decoder".to_string())
        .spawn(move || {
            if let Err(e) = threads::audio_decoder::run(audio_state, audio_rx) {
                error!("Audio decoder error: {}", e);
            }
        })?;

    // Run UI on main thread (required for SDL2 on Windows)
    info!("Starting UI...");
    if let Err(e) = ui::renderer::run(Arc::clone(&state)) {
        error!("UI error: {}", e);
    }

    // Signal threads to stop
    state.running.store(false, Ordering::SeqCst);

    // Wait for threads to finish
    let _ = usb_handle.join();
    let _ = demux_handle.join();
    let _ = video_handle.join();
    let _ = audio_handle.join();

    info!("Wolfkrypt Host stopped.");
    Ok(())
}
