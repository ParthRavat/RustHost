//! SDL2 Window and Rendering
//!
//! Handles window creation, event loop, and frame rendering.

use anyhow::Result;
use log::{debug, error, info, warn};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crate::AppState;

/// Default window width
const DEFAULT_WIDTH: u32 = 1280;
/// Default window height (16:9 aspect ratio)
const DEFAULT_HEIGHT: u32 = 720;
/// Window title
const WINDOW_TITLE: &str = "Wolfkrypt Host";
/// Target frame rate
const TARGET_FPS: u32 = 60;

/// Main entry point for UI (runs on main thread)
pub fn run(state: Arc<AppState>) -> Result<()> {
    info!("Initializing SDL2...");

    // Initialize SDL2
    let sdl_context = sdl2::init()
        .map_err(|e| anyhow::anyhow!("Failed to init SDL2: {}", e))?;

    let video_subsystem = sdl_context
        .video()
        .map_err(|e| anyhow::anyhow!("Failed to init video: {}", e))?;

    let audio_subsystem = sdl_context
        .audio()
        .map_err(|e| anyhow::anyhow!("Failed to init audio: {}", e))?;

    // Create window
    let window = video_subsystem
        .window(WINDOW_TITLE, DEFAULT_WIDTH, DEFAULT_HEIGHT)
        .position_centered()
        .resizable()
        .build()
        .map_err(|e| anyhow::anyhow!("Failed to create window: {}", e))?;

    // Create renderer with hardware acceleration
    let mut canvas = window
        .into_canvas()
        .accelerated()
        .present_vsync()
        .build()
        .map_err(|e| anyhow::anyhow!("Failed to create canvas: {}", e))?;

    info!("Window created: {}x{}", DEFAULT_WIDTH, DEFAULT_HEIGHT);

    // Get texture creator for video frames
    let texture_creator = canvas.texture_creator();

    // Create placeholder texture (will be replaced with video frames)
    // For now, just show a waiting screen
    canvas.set_draw_color(Color::RGB(30, 30, 40));
    canvas.clear();
    canvas.present();

    // Event loop
    let mut event_pump = sdl_context
        .event_pump()
        .map_err(|e| anyhow::anyhow!("Failed to get event pump: {}", e))?;

    let frame_duration = Duration::from_secs_f64(1.0 / TARGET_FPS as f64);

    info!("Entering event loop");

    while state.running.load(Ordering::SeqCst) {
        let frame_start = std::time::Instant::now();

        // Handle events
        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => {
                    info!("Quit event received");
                    state.running.store(false, Ordering::SeqCst);
                }

                Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => {
                    info!("Escape pressed, exiting");
                    state.running.store(false, Ordering::SeqCst);
                }

                Event::KeyDown {
                    keycode: Some(Keycode::Q),
                    ..
                } => {
                    info!("Q pressed, exiting");
                    state.running.store(false, Ordering::SeqCst);
                }

                Event::Window { win_event, .. } => {
                    handle_window_event(win_event);
                }

                _ => {}
            }
        }

        // Render frame
        // TODO: Get frame from video decoder and render texture
        render_waiting_screen(&mut canvas);

        // Present frame
        canvas.present();

        // Frame rate limiting
        let elapsed = frame_start.elapsed();
        if elapsed < frame_duration {
            std::thread::sleep(frame_duration - elapsed);
        }
    }

    info!("UI loop ended");
    Ok(())
}

/// Handle window events
fn handle_window_event(event: sdl2::event::WindowEvent) {
    use sdl2::event::WindowEvent;

    match event {
        WindowEvent::Resized(w, h) => {
            debug!("Window resized: {}x{}", w, h);
        }
        WindowEvent::Minimized => {
            debug!("Window minimized");
        }
        WindowEvent::Restored => {
            debug!("Window restored");
        }
        WindowEvent::FocusGained => {
            debug!("Window focused");
        }
        WindowEvent::FocusLost => {
            debug!("Window unfocused");
        }
        _ => {}
    }
}

/// Render waiting screen (no video yet)
fn render_waiting_screen(canvas: &mut sdl2::render::Canvas<sdl2::video::Window>) {
    // Dark background
    canvas.set_draw_color(Color::RGB(30, 30, 40));
    canvas.clear();

    // Draw a simple status indicator (centered rectangle)
    let (width, height) = canvas.output_size().unwrap_or((DEFAULT_WIDTH, DEFAULT_HEIGHT));
    let rect_size = 100;
    let x = (width as i32 - rect_size) / 2;
    let y = (height as i32 - rect_size) / 2;

    canvas.set_draw_color(Color::RGB(80, 80, 100));
    let _ = canvas.fill_rect(sdl2::rect::Rect::new(x, y, rect_size as u32, rect_size as u32));

    // Inner indicator
    canvas.set_draw_color(Color::RGB(100, 150, 200));
    let inner_size = 60;
    let inner_x = (width as i32 - inner_size) / 2;
    let inner_y = (height as i32 - inner_size) / 2;
    let _ = canvas.fill_rect(sdl2::rect::Rect::new(
        inner_x,
        inner_y,
        inner_size as u32,
        inner_size as u32,
    ));
}
