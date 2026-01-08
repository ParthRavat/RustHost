# Wolfkrypt Host

Windows screen mirroring host for the Wolfkrypt Android app.

## Features

- USB AOA 2.0 connection (no ADB needed)
- H.264 hardware-accelerated video decoding
- AAC audio playback
- Ed25519 authentication
- 60fps low-latency streaming

## Building

### Prerequisites
- Rust 1.70+
- FFmpeg 7.0+ (for development)

### Development Build
```bash
cargo build
```

### Release Build
Push to GitHub and download the installer from Actions artifacts.

## Usage

1. Install `WolfkryptSetup.exe` on Windows
2. Connect Android device via USB
3. Open Wolfkrypt app on Android
4. Grant screen capture permission
5. Streaming starts automatically

## License

MIT License - see [LICENSE](LICENSE)
