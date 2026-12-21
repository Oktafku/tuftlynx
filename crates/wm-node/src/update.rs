//! Firmware update check: accept only images signed with the update key and newer than the installed version
//! (WM-SEC-05).
//!
//! Image layout: `b"WMFW"`, version (u32, little endian), payload, then a 64-byte Ed25519 signature over everything
//! before it. The signature covers the magic and version, so neither can be changed without breaking it.

use wm_shared::VerifyingKey;

/// First bytes of every image.
pub const MAGIC: &[u8; 4] = b"WMFW";
const HEADER_LEN: usize = 8;
const SIGNATURE_LEN: usize = 64;

/// Why an update image was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// Not an image: too short or wrong magic.
    Malformed,
    /// Signature doesn't verify with the update key.
    BadSignature,
    /// Same or older version than the installed one (rollback).
    NotNewer {
        /// Installed version.
        installed: u32,
        /// Version in the image.
        offered: u32,
    },
}

/// Checks an update image. Returns its version when it may be installed.
///
/// # Errors
///
/// [`UpdateError`] says why the image is refused.
pub fn verify(image: &[u8], update_key: &VerifyingKey, installed: u32) -> Result<u32, UpdateError> {
    if image.len() < HEADER_LEN + SIGNATURE_LEN || &image[..4] != MAGIC {
        return Err(UpdateError::Malformed);
    }
    let (signed, sig) = image.split_at(image.len() - SIGNATURE_LEN);
    let sig: &[u8; SIGNATURE_LEN] = sig.try_into().map_err(|_| UpdateError::Malformed)?;
    update_key
        .verify_strict(signed, &wm_shared::frame::signature_from_bytes(sig))
        .map_err(|_| UpdateError::BadSignature)?;
    let offered = u32::from_le_bytes([image[4], image[5], image[6], image[7]]);
    if offered <= installed {
        return Err(UpdateError::NotNewer { installed, offered });
    }
    Ok(offered)
}

#[cfg(test)]
mod tests {
    use super::{MAGIC, UpdateError, verify};
    use wm_shared::SigningKey;
    use wm_shared::frame::sign_bytes;

    fn image(version: u32, key: &SigningKey) -> Vec<u8> {
        let mut img = MAGIC.to_vec();
        img.extend_from_slice(&version.to_le_bytes());
        img.extend_from_slice(b"firmware payload");
        let sig = sign_bytes(key, &img);
        img.extend_from_slice(&sig);
        img
    }

    fn maker() -> SigningKey {
        SigningKey::from_bytes(&[42; 32])
    }

    mod wm_sec_05 {
        use super::{SigningKey, UpdateError, image, maker, verify};

        #[test]
        fn newer_image_signed_by_the_maker_is_accepted() {
            assert_eq!(verify(&image(8, &maker()), &maker().verifying_key(), 7), Ok(8));
        }

        #[test]
        fn image_signed_by_another_key_is_refused() {
            let other = SigningKey::from_bytes(&[1; 32]);
            assert_eq!(
                verify(&image(8, &other), &maker().verifying_key(), 7),
                Err(UpdateError::BadSignature)
            );
        }

        #[test]
        fn older_or_same_version_is_refused_as_rollback() {
            let key = maker().verifying_key();
            assert_eq!(
                verify(&image(7, &maker()), &key, 7),
                Err(UpdateError::NotNewer {
                    installed: 7,
                    offered: 7
                })
            );
            assert_eq!(
                verify(&image(3, &maker()), &key, 7),
                Err(UpdateError::NotNewer {
                    installed: 7,
                    offered: 3
                })
            );
        }

        #[test]
        fn raising_the_version_after_signing_breaks_the_signature() {
            let mut img = image(8, &maker());
            img[4] = 99;
            assert_eq!(
                verify(&img, &maker().verifying_key(), 7),
                Err(UpdateError::BadSignature)
            );
        }

        #[test]
        fn payload_change_or_garbage_is_refused() {
            let mut img = image(8, &maker());
            img[10] ^= 1;
            assert_eq!(
                verify(&img, &maker().verifying_key(), 7),
                Err(UpdateError::BadSignature)
            );
            assert_eq!(
                verify(b"WMFW", &maker().verifying_key(), 7),
                Err(UpdateError::Malformed)
            );
        }
    }
}
