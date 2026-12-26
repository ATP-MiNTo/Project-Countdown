//! The check of a saved installer against the built-in updater key.

use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};

/// Whether `bytes` were signed with `pubkey` as this `version`. Key and signature
/// are as the config and `latest.json` hold them: base64 of the minisign text.
/// The version sits in the signed comment, so an old installer cannot pass as new.
pub fn verify(bytes: &[u8], signature: &str, pubkey: &str, version: &str) -> bool {
    let text = |encoded: &str| String::from_utf8(STANDARD.decode(encoded.trim()).ok()?).ok();
    let (Some(key), Some(signature)) = (text(pubkey), text(signature)) else {
        return false;
    };
    let (Ok(key), Ok(signature)) = (PublicKey::decode(&key), Signature::decode(&signature)) else {
        return false;
    };
    // The comment counts only once the whole signature has been checked.
    key.verify(bytes, &signature, true).is_ok()
        && signed_version(signature.trusted_comment()) == Some(version)
}

fn signed_version(comment: &str) -> Option<&str> {
    comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Signed by a key that was thrown away: the bytes `test installer`, version 9.9.9.
    pub const BYTES: &[u8] = b"test installer";
    pub const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDg0QkMzMDZEMEFGRkNEREUKUldUZXpmOEtiVEM4aEVhK015ditnRFI4Q3oxV1VIT0J4QTd3YUxBZ3BjaGtPVit5ZkNSWHd0cTEK";
    pub const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUZXpmOEtiVEM4aEhMdVF6bUNqL3U3MW1nVUZPTHlkbFNIQitvN3pJaVpPRTFxRVZRaTlMMjB0WXV4cXF2N215YzF6eWZUaHFPOXFFL216RXFId09lUHVGUXB3R2JHOXdnPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MzE2MjU2CWZpbGU6dAl2ZXJzaW9uOjkuOS45CnNkY1VXR1NrYTRNK0ZERzBzVnpZRjFyY0p0dDhyemdpRDErNjNxQnNZVnZjMlAxV3FjTk5TeWZYK2RSWHMyOWtuNCtiZzltbzhFaWozQVVlMDRMekFRPT0K";

    #[test]
    fn the_right_file_key_and_version() {
        assert!(verify(BYTES, SIGNATURE, PUBKEY, "9.9.9"));
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(!verify(b"test installeR", SIGNATURE, PUBKEY, "9.9.9"));
        assert!(!verify(b"", SIGNATURE, PUBKEY, "9.9.9"));
        assert!(!verify(BYTES, SIGNATURE, PUBKEY, "9.9.10"));
        for junk in ["", "!!!", "aGVsbG8=", "//79"] {
            assert!(!verify(BYTES, junk, PUBKEY, "9.9.9"), "{junk}");
            assert!(!verify(BYTES, SIGNATURE, junk, "9.9.9"), "{junk}");
        }
        assert!(!verify(BYTES, PUBKEY, SIGNATURE, "9.9.9"));
        // A changed comment breaks the signature over it.
        let text = String::from_utf8(STANDARD.decode(SIGNATURE).unwrap()).unwrap();
        let forged = STANDARD.encode(text.replace("version:9.9.9", "version:9.9.10"));
        assert!(!verify(BYTES, &forged, PUBKEY, "9.9.10"));
    }

    #[test]
    fn reads_the_version_field() {
        let comment = "timestamp:1\tfile:a.exe\tversion:1.2.3";
        assert_eq!(signed_version(comment), Some("1.2.3"));
        assert_eq!(signed_version("timestamp:1\tfile:version:2"), None);
    }
}
