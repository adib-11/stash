//! Shared by the release job and the desktop installer.
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};

fn decode(value: &str) -> Result<String, String> {
    STANDARD
        .decode(value.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| "Invalid update signing data.".into())
}

pub fn verify(
    bytes: &[u8],
    key: &str,
    signature: &str,
    name: &str,
    version: &str,
) -> Result<(), String> {
    let public = PublicKey::decode(&decode(key)?).map_err(|_| "Invalid update public key.")?;
    let signature =
        Signature::decode(&decode(signature)?).map_err(|_| "Invalid update signature.")?;
    public
        .verify(bytes, &signature, false)
        .map_err(|_| "Update signature verification failed.")?;
    // Tauri signs the filename and version in the trusted comment. Require both
    // so that even the two Mac archives of one release cannot be interchanged.
    for (prefix, expected) in [("file:", name), ("version:", version)] {
        let mut values = signature
            .trusted_comment()
            .split('\t')
            .filter_map(|s| s.strip_prefix(prefix));
        if values.next() != Some(expected) || values.next().is_some() {
            return Err("The signed update does not match this platform and version.".into());
        }
    }
    Ok(())
}
