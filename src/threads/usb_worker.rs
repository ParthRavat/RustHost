//! USB AOA 2.0 Worker Thread
//!
//! Handles USB device discovery, AOA handshake, authentication,
//! and continuous bulk transfer reads.

use anyhow::{Context, Result};
use crossbeam_channel::Sender;
use log::{debug, error, info, warn};
use rusb::{Device, DeviceHandle, GlobalContext, UsbContext};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crate::crypto::Ed25519Signer;
use crate::protocol::{
    build_auth_response, parse_packet, PacketHeader, Packet,
    HEADER_TOTAL_SIZE, MAX_PAYLOAD_SIZE, USB_BUFFER_SIZE, USB_TIMEOUT_MS,
    PACKET_TYPE_AUTH_CHALLENGE, PACKET_TYPE_AUTH_SUCCESS, PACKET_TYPE_AUTH_FAIL,
};
use crate::AppState;

// =============================================================================
// AOA Constants
// =============================================================================

/// AOA accessory manufacturer string
const AOA_MANUFACTURER: &str = "Wolfkrypt";
/// AOA accessory model string
const AOA_MODEL: &str = "ScreenMirror";
/// AOA accessory version string
const AOA_VERSION: &str = "1.0";
/// AOA accessory description
const AOA_DESCRIPTION: &str = "Wolfkrypt Screen Mirror Host";
/// AOA accessory URI
const AOA_URI: &str = "https://wolfkrypt.com";
/// AOA accessory serial
const AOA_SERIAL: &str = "WK-HOST-001";

/// Google Vendor ID
const GOOGLE_VID: u16 = 0x18D1;
/// AOA Product IDs (accessory mode)
const AOA_PID_ACCESSORY: u16 = 0x2D00;
const AOA_PID_ACCESSORY_ADB: u16 = 0x2D01;
const AOA_PID_AUDIO: u16 = 0x2D02;
const AOA_PID_AUDIO_ADB: u16 = 0x2D03;
const AOA_PID_ACCESSORY_AUDIO: u16 = 0x2D04;
const AOA_PID_ACCESSORY_AUDIO_ADB: u16 = 0x2D05;

/// AOA control requests
const AOA_GET_PROTOCOL: u8 = 51;
const AOA_SEND_STRING: u8 = 52;
const AOA_START_ACCESSORY: u8 = 53;

/// AOA string indices
const AOA_STRING_MANUFACTURER: u16 = 0;
const AOA_STRING_MODEL: u16 = 1;
const AOA_STRING_DESCRIPTION: u16 = 2;
const AOA_STRING_VERSION: u16 = 3;
const AOA_STRING_URI: u16 = 4;
const AOA_STRING_SERIAL: u16 = 5;

/// USB interface/endpoint constants
const AOA_INTERFACE: u8 = 0;
const BULK_TIMEOUT: Duration = Duration::from_millis(USB_TIMEOUT_MS);

// =============================================================================
// USB Worker Entry Point
// =============================================================================

/// Main entry point for USB worker thread
pub fn run(state: Arc<AppState>, raw_tx: Sender<Vec<u8>>) -> Result<()> {
    info!("USB worker started");

    while state.running.load(Ordering::SeqCst) {
        match find_and_connect(&state, &raw_tx) {
            Ok(()) => {
                info!("USB connection closed normally");
            }
            Err(e) => {
                warn!("USB connection error: {}", e);
            }
        }

        // Wait before retrying
        if state.running.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    info!("USB worker stopped");
    Ok(())
}

// =============================================================================
// Device Discovery & Connection
// =============================================================================

/// Find Android device and establish AOA connection
fn find_and_connect(state: &Arc<AppState>, raw_tx: &Sender<Vec<u8>>) -> Result<()> {
    // Try to find a device already in accessory mode
    if let Some(device) = find_accessory_device()? {
        info!("Found device already in accessory mode");
        return handle_accessory_connection(state, device, raw_tx);
    }

    // Try to find an Android device and switch it to accessory mode
    if let Some(device) = find_android_device()? {
        info!("Found Android device, attempting AOA handshake");
        switch_to_accessory_mode(device)?;
        // Device will reconnect in accessory mode, wait for it
        std::thread::sleep(Duration::from_secs(2));
        
        if let Some(accessory) = find_accessory_device()? {
            return handle_accessory_connection(state, accessory, raw_tx);
        }
    }

    debug!("No suitable USB device found");
    Ok(())
}

/// Find a device already in AOA accessory mode
fn find_accessory_device() -> Result<Option<Device<GlobalContext>>> {
    for device in rusb::devices()?.iter() {
        let desc = device.device_descriptor()?;
        if desc.vendor_id() == GOOGLE_VID && is_aoa_pid(desc.product_id()) {
            return Ok(Some(device));
        }
    }
    Ok(None)
}

/// Check if product ID indicates AOA accessory mode
fn is_aoa_pid(pid: u16) -> bool {
    matches!(
        pid,
        AOA_PID_ACCESSORY
            | AOA_PID_ACCESSORY_ADB
            | AOA_PID_AUDIO
            | AOA_PID_AUDIO_ADB
            | AOA_PID_ACCESSORY_AUDIO
            | AOA_PID_ACCESSORY_AUDIO_ADB
    )
}

/// Find any Android device (not yet in accessory mode)
fn find_android_device() -> Result<Option<Device<GlobalContext>>> {
    for device in rusb::devices()?.iter() {
        let desc = device.device_descriptor()?;
        // Check if device supports AOA protocol
        if let Ok(handle) = device.open() {
            if let Ok(protocol) = get_aoa_protocol(&handle) {
                if protocol >= 1 {
                    info!(
                        "Found Android device: VID={:04X}, PID={:04X}, AOA v{}",
                        desc.vendor_id(),
                        desc.product_id(),
                        protocol
                    );
                    return Ok(Some(device));
                }
            }
        }
    }
    Ok(None)
}

/// Get AOA protocol version from device
fn get_aoa_protocol(handle: &DeviceHandle<GlobalContext>) -> Result<u16> {
    let mut buf = [0u8; 2];
    let timeout = Duration::from_millis(1000);

    handle.read_control(
        rusb::request_type(
            rusb::Direction::In,
            rusb::RequestType::Vendor,
            rusb::Recipient::Device,
        ),
        AOA_GET_PROTOCOL,
        0,
        0,
        &mut buf,
        timeout,
    )?;

    Ok(u16::from_le_bytes(buf))
}

/// Switch device to AOA accessory mode
fn switch_to_accessory_mode(device: Device<GlobalContext>) -> Result<()> {
    let handle = device.open()?;
    let timeout = Duration::from_millis(1000);

    // Send accessory identification strings
    send_aoa_string(&handle, AOA_STRING_MANUFACTURER, AOA_MANUFACTURER, timeout)?;
    send_aoa_string(&handle, AOA_STRING_MODEL, AOA_MODEL, timeout)?;
    send_aoa_string(&handle, AOA_STRING_DESCRIPTION, AOA_DESCRIPTION, timeout)?;
    send_aoa_string(&handle, AOA_STRING_VERSION, AOA_VERSION, timeout)?;
    send_aoa_string(&handle, AOA_STRING_URI, AOA_URI, timeout)?;
    send_aoa_string(&handle, AOA_STRING_SERIAL, AOA_SERIAL, timeout)?;

    // Start accessory mode
    handle.write_control(
        rusb::request_type(
            rusb::Direction::Out,
            rusb::RequestType::Vendor,
            rusb::Recipient::Device,
        ),
        AOA_START_ACCESSORY,
        0,
        0,
        &[],
        timeout,
    )?;

    info!("AOA handshake complete, device will reconnect in accessory mode");
    Ok(())
}

/// Send a string to the AOA device
fn send_aoa_string(
    handle: &DeviceHandle<GlobalContext>,
    index: u16,
    value: &str,
    timeout: Duration,
) -> Result<()> {
    let bytes = value.as_bytes();
    handle.write_control(
        rusb::request_type(
            rusb::Direction::Out,
            rusb::RequestType::Vendor,
            rusb::Recipient::Device,
        ),
        AOA_SEND_STRING,
        0,
        index,
        bytes,
        timeout,
    )?;
    Ok(())
}

// =============================================================================
// Accessory Mode Connection
// =============================================================================

/// Handle connection to device in accessory mode
fn handle_accessory_connection(
    state: &Arc<AppState>,
    device: Device<GlobalContext>,
    raw_tx: &Sender<Vec<u8>>,
) -> Result<()> {
    let mut handle = device.open()?;

    // Claim interface
    handle.claim_interface(AOA_INTERFACE)?;

    // Find bulk endpoints
    let (ep_in, ep_out) = find_bulk_endpoints(&device)?;
    info!("Bulk endpoints: IN={:#04X}, OUT={:#04X}", ep_in, ep_out);

    // Perform authentication
    authenticate(&handle, ep_in, ep_out, &state.private_key_path)?;

    // Enter main read loop
    read_loop(state, &handle, ep_in, raw_tx)?;

    // Release interface
    handle.release_interface(AOA_INTERFACE)?;

    Ok(())
}

/// Find bulk IN and OUT endpoints
fn find_bulk_endpoints(device: &Device<GlobalContext>) -> Result<(u8, u8)> {
    let config = device.active_config_descriptor()?;

    for interface in config.interfaces() {
        for descriptor in interface.descriptors() {
            let mut ep_in = None;
            let mut ep_out = None;

            for endpoint in descriptor.endpoint_descriptors() {
                if endpoint.transfer_type() == rusb::TransferType::Bulk {
                    match endpoint.direction() {
                        rusb::Direction::In => ep_in = Some(endpoint.address()),
                        rusb::Direction::Out => ep_out = Some(endpoint.address()),
                    }
                }
            }

            if let (Some(i), Some(o)) = (ep_in, ep_out) {
                return Ok((i, o));
            }
        }
    }

    anyhow::bail!("Could not find bulk endpoints");
}

// =============================================================================
// Authentication
// =============================================================================

/// Perform Ed25519 authentication with the Android device
fn authenticate(
    handle: &DeviceHandle<GlobalContext>,
    ep_in: u8,
    ep_out: u8,
    key_path: &str,
) -> Result<()> {
    info!("Starting authentication...");

    // Load private key
    let signer = Ed25519Signer::from_pem_file(key_path)
        .context("Failed to load private key")?;

    // Read challenge packet
    let mut buf = vec![0u8; USB_BUFFER_SIZE];
    let timeout = Duration::from_secs(5);

    let len = handle.read_bulk(ep_in, &mut buf, timeout)?;
    if len < HEADER_TOTAL_SIZE {
        anyhow::bail!("Incomplete challenge header");
    }

    let header = PacketHeader::from_bytes(&buf[..HEADER_TOTAL_SIZE])?;
    if header.packet_type != PACKET_TYPE_AUTH_CHALLENGE {
        anyhow::bail!("Expected auth challenge, got type {:#04X}", header.packet_type);
    }

    let challenge = &buf[HEADER_TOTAL_SIZE..HEADER_TOTAL_SIZE + header.length as usize];
    debug!("Received challenge: {} bytes", challenge.len());

    // Sign challenge
    let signature = signer.sign_challenge(challenge)?;
    debug!("Generated signature: {} bytes", signature.len());

    // Send response
    let response_packet = build_auth_response(&signature)?;
    handle.write_bulk(ep_out, &response_packet, timeout)?;
    debug!("Sent auth response");

    // Wait for success/fail
    let len = handle.read_bulk(ep_in, &mut buf, timeout)?;
    if len < HEADER_TOTAL_SIZE {
        anyhow::bail!("Incomplete auth result header");
    }

    let header = PacketHeader::from_bytes(&buf[..HEADER_TOTAL_SIZE])?;
    match header.packet_type {
        PACKET_TYPE_AUTH_SUCCESS => {
            info!("Authentication successful!");
            Ok(())
        }
        PACKET_TYPE_AUTH_FAIL => {
            anyhow::bail!("Authentication failed: signature rejected");
        }
        _ => {
            anyhow::bail!("Unexpected auth response type: {:#04X}", header.packet_type);
        }
    }
}

// =============================================================================
// Read Loop
// =============================================================================

/// Main loop for reading data from USB and sending to demuxer
fn read_loop(
    state: &Arc<AppState>,
    handle: &DeviceHandle<GlobalContext>,
    ep_in: u8,
    raw_tx: &Sender<Vec<u8>>,
) -> Result<()> {
    let mut buf = vec![0u8; USB_BUFFER_SIZE];

    info!("Entering USB read loop");

    while state.running.load(Ordering::SeqCst) {
        match handle.read_bulk(ep_in, &mut buf, BULK_TIMEOUT) {
            Ok(len) if len > 0 => {
                // Send raw data to demuxer
                if raw_tx.send(buf[..len].to_vec()).is_err() {
                    warn!("Demuxer channel closed");
                    break;
                }
            }
            Ok(_) => {
                // Zero-length read, continue
            }
            Err(rusb::Error::Timeout) => {
                // Timeout is normal, continue
            }
            Err(rusb::Error::NoDevice) => {
                info!("USB device disconnected");
                break;
            }
            Err(e) => {
                error!("USB read error: {}", e);
                break;
            }
        }
    }

    Ok(())
}
