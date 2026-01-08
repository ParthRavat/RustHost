
//! Ed25519 cryptographic operations for authentication

use anyhow::{Context, Result};
use ed25519_dalek::{Signature, Signer, SigningKey};
use std::fs;
use std::path::Path;
use thiserror::Error;

/// Errors that can occur during cryptographic operations
#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("Failed to read private key file: {0}")]
    KeyFileError(String),

    #[error("Invalid PEM format")]
    InvalidPemFormat,

    #[error("Invalid key data")]
    InvalidKeyData,

    #[error("Signing failed: {0}")]
    SigningError(String),
}

/// Ed25519 signer for authentication challenges
pub struct Ed25519Signer {
    signing_key: SigningKey,
}

impl Ed25519Signer {
    /// Load Ed25519 private key from PEM file
    pub fn from_pem_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let pem_content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read key file: {:?}", path.as_ref()))?;

        Self::from_pem(&pem_content)
    }

    /// Parse Ed25519 private key from PEM string
    pub fn from_pem(pem: &str) -> Result<Self> {
        // Extract base64 content from PEM
        let key_bytes = parse_pem_private_key(pem)?;

        // For Ed25519, the private key is 32 bytes
        // OpenSSL PEM format wraps it in an ASN.1 structure
        let seed = extract_ed25519_seed(&key_bytes)?;

        let signing_key = SigningKey::from_bytes(&seed);

        Ok(Ed25519Signer { signing_key })
    }

    /// Sign a 32-byte challenge and return 64-byte signature
    pub fn sign_challenge(&self, challenge: &[u8]) -> Result<Vec<u8>> {
        if challenge.len() != 32 {
            anyhow::bail!("Challenge must be exactly 32 bytes, got {}", challenge.len());
        }

        let signature: Signature = self.signing_key.sign(challenge);
        Ok(signature.to_bytes().to_vec())
    }

    /// Get the public key bytes for verification
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.signing_key.verifying_key().to_bytes()
    }
}

/// Parse PEM-encoded private key and return raw bytes
fn parse_pem_private_key(pem: &str) -> Result<Vec<u8>> {
    // Find the base64 content between the PEM markers
    let start_marker = "-----BEGIN PRIVATE KEY-----";
    let end_marker = "-----END PRIVATE KEY-----";

    let start = pem
        .find(start_marker)
        .ok_or(CryptoError::InvalidPemFormat)?
        + start_marker.len();

    let end = pem
        .find(end_marker)
        .ok_or(CryptoError::InvalidPemFormat)?;

    let base64_content: String = pem[start..end]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    // Decode base64
    use base64::{engine::general_purpose::STANDARD, Engine};
    let bytes = STANDARD
        .decode(&base64_content)
        .map_err(|_| CryptoError::InvalidPemFormat)?;

    Ok(bytes)
}

/// Extract the 32-byte Ed25519 seed from ASN.1 DER structure
///
/// The OpenSSL Ed25519 private key format is:
/// SEQUENCE {
///   INTEGER 0 (version)
///   SEQUENCE { OID 1.3.101.112 (Ed25519) }
///   OCTET STRING (contains OCTET STRING with 32-byte seed)
/// }
fn extract_ed25519_seed(der: &[u8]) -> Result<[u8; 32]> {
    // The Ed25519 OID is 1.3.101.112 = 06 03 2B 65 70
    // In a typical OpenSSL Ed25519 private key, the 32-byte seed
    // is at offset 16 (after the ASN.1 headers and OID)

    // Look for the pattern: 04 20 (OCTET STRING of length 32)
    // which contains the actual seed
    for i in 0..der.len().saturating_sub(33) {
        if der[i] == 0x04 && der[i + 1] == 0x20 {
            let seed_start = i + 2;
            if seed_start + 32 <= der.len() {
                let mut seed = [0u8; 32];
                seed.copy_from_slice(&der[seed_start..seed_start + 32]);
                return Ok(seed);
            }
        }
    }

    Err(CryptoError::InvalidKeyData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test PEM key (for testing only - not a real secret)
    const TEST_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEILBJfMJxKxYP7gN3Z1d5XWoNLxYfHxKmS0sM+JdTYVjD
-----END PRIVATE KEY-----"#;

    #[test]
    fn test_pem_parsing() {
        let result = Ed25519Signer::from_pem(TEST_PEM);
        assert!(result.is_ok(), "Failed to parse PEM: {:?}", result.err());
    }

    #[test]
    fn test_sign_challenge() {
        let signer = Ed25519Signer::from_pem(TEST_PEM).unwrap();
        let challenge = [0u8; 32];
        let signature = signer.sign_challenge(&challenge).unwrap();
        assert_eq!(signature.len(), 64);
    }

    #[test]
    fn test_invalid_challenge_length() {
        let signer = Ed25519Signer::from_pem(TEST_PEM).unwrap();
        let short_challenge = [0u8; 16];
        let result = signer.sign_challenge(&short_challenge);
        assert!(result.is_err());
    }
}
