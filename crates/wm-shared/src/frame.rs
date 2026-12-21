//! Signed frame: one reading plus node ID and counter, signed with the node's Ed25519 key.
//!
//! Layout: postcard-encoded [`Body`] followed by the 64-byte signature over `DOMAIN || body`. A frame is at most
//! [`MAX_FRAME_LEN`] bytes, and [`Reading`] holds scalars only, so a frame can't carry audio (WM-SEC-06).

pub use ed25519_dalek::Signature;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Largest frame, signature included (WM-PERF-05).
pub const MAX_FRAME_LEN: usize = 128;
/// Ed25519 signature length.
pub const SIGNATURE_LEN: usize = 64;
/// Frame format version written by this code.
pub const VERSION: u8 = 1;
/// Prefix of every signed message, so a frame signature can't be reused as any other signature.
const DOMAIN: &[u8] = b"wm-frame-v1";

/// One second of a node's values, in fixed-point units.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// End of the second the reading covers, node clock, milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
    /// Air temperature in 0.01 °C.
    pub temperature_centi_c: i16,
    /// Relative humidity in 0.1 %.
    pub humidity_deci_pct: u16,
    /// `L_Aeq` over the second, in 0.01 dB.
    pub laeq_centi_db: u16,
    /// `L_AFmax` in the second, in 0.01 dB.
    pub lafmax_centi_db: u16,
    /// `L_Cpeak` in the second, in 0.01 dB.
    pub lcpeak_centi_db: u16,
    /// CO2 concentration in ppm.
    pub co2_ppm: u16,
    /// Illuminance in lux.
    pub illuminance_lux: u32,
}

/// Verified content of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Sending node.
    pub node_id: u32,
    /// Per-node counter; must increase from frame to frame (WM-SEC-03).
    pub counter: u64,
    /// The reading.
    pub reading: Reading,
}

#[derive(Serialize, Deserialize)]
struct Body {
    version: u8,
    node_id: u32,
    counter: u64,
    reading: Reading,
}

/// Encoded frame bytes, on the stack.
#[derive(Clone, Copy, Debug)]
pub struct FrameBytes {
    buf: [u8; MAX_FRAME_LEN],
    len: usize,
}

impl FrameBytes {
    /// The encoded frame.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// Why a frame was rejected before or at signature check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Longer than [`MAX_FRAME_LEN`].
    TooLong,
    /// Not a frame: bad encoding, wrong length or trailing bytes.
    Malformed,
    /// A format version this code doesn't read.
    UnknownVersion(u8),
    /// The signature doesn't verify with the node's key.
    BadSignature,
}

impl Frame {
    /// Encodes and signs the frame with the node's key.
    ///
    /// # Panics
    ///
    /// Never in practice: a body holds only fixed-size scalars, so it always fits the buffer.
    pub fn seal(&self, key: &SigningKey) -> FrameBytes {
        let body = Body {
            version: VERSION,
            node_id: self.node_id,
            counter: self.counter,
            reading: self.reading,
        };
        let mut buf = [0u8; MAX_FRAME_LEN];
        let body_len = postcard::to_slice(&body, &mut buf[..MAX_FRAME_LEN - SIGNATURE_LEN])
            .expect("a body of scalars always fits in 64 bytes")
            .len();
        let signature = key.sign(&message(&buf[..body_len]));
        buf[body_len..body_len + SIGNATURE_LEN].copy_from_slice(&signature.to_bytes());
        FrameBytes {
            buf,
            len: body_len + SIGNATURE_LEN,
        }
    }
}

/// A decoded frame whose signature is not checked yet. The gateway looks up the node's key by
/// [`UnverifiedFrame::node_id`] and then calls [`UnverifiedFrame::verify`].
#[derive(Debug)]
pub struct UnverifiedFrame<'a> {
    frame: Frame,
    body: &'a [u8],
    signature: Signature,
}

impl<'a> UnverifiedFrame<'a> {
    /// Decodes a frame without trusting it.
    ///
    /// # Errors
    ///
    /// [`FrameError::TooLong`], [`FrameError::Malformed`] or [`FrameError::UnknownVersion`].
    pub fn decode(bytes: &'a [u8]) -> Result<Self, FrameError> {
        if bytes.len() > MAX_FRAME_LEN {
            return Err(FrameError::TooLong);
        }
        let (body, rest) = postcard::take_from_bytes::<Body>(bytes).map_err(|_| FrameError::Malformed)?;
        let sig: &[u8; SIGNATURE_LEN] = rest.try_into().map_err(|_| FrameError::Malformed)?;
        if body.version != VERSION {
            return Err(FrameError::UnknownVersion(body.version));
        }
        Ok(Self {
            frame: Frame {
                node_id: body.node_id,
                counter: body.counter,
                reading: body.reading,
            },
            body: &bytes[..bytes.len() - SIGNATURE_LEN],
            signature: Signature::from_bytes(sig),
        })
    }

    /// The node the frame claims to come from. Not trusted until [`Self::verify`] passes.
    pub fn node_id(&self) -> u32 {
        self.frame.node_id
    }

    /// Checks the signature with the node's public key.
    ///
    /// # Errors
    ///
    /// [`FrameError::BadSignature`] if the frame was not signed by this key or was changed after signing.
    pub fn verify(self, key: &VerifyingKey) -> Result<Frame, FrameError> {
        key.verify_strict(&message(self.body), &self.signature)
            .map(|()| self.frame)
            .map_err(|_| FrameError::BadSignature)
    }
}

/// Ed25519 signature over arbitrary bytes (used for update images and tests).
pub fn sign_bytes(key: &SigningKey, bytes: &[u8]) -> [u8; SIGNATURE_LEN] {
    key.sign(bytes).to_bytes()
}

/// Signature value from its 64 bytes.
pub fn signature_from_bytes(bytes: &[u8; SIGNATURE_LEN]) -> Signature {
    Signature::from_bytes(bytes)
}

fn message(body: &[u8]) -> heapless_msg::Msg {
    heapless_msg::Msg::new(DOMAIN, body)
}

/// Fixed-size buffer for `DOMAIN || body`, so signing needs no heap.
mod heapless_msg {
    use super::{MAX_FRAME_LEN, SIGNATURE_LEN};

    const CAP: usize = 16 + MAX_FRAME_LEN - SIGNATURE_LEN;

    pub(super) struct Msg {
        buf: [u8; CAP],
        len: usize,
    }

    impl Msg {
        pub(super) fn new(domain: &[u8], body: &[u8]) -> Self {
            let mut buf = [0u8; CAP];
            let len = domain.len() + body.len();
            buf[..domain.len()].copy_from_slice(domain);
            buf[domain.len()..len].copy_from_slice(body);
            Self { buf, len }
        }
    }

    impl core::ops::Deref for Msg {
        type Target = [u8];
        fn deref(&self) -> &[u8] {
            &self.buf[..self.len]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, FrameError, MAX_FRAME_LEN, Reading, UnverifiedFrame};
    use ed25519_dalek::SigningKey;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn largest_reading() -> Reading {
        Reading {
            timestamp_ms: u64::MAX,
            temperature_centi_c: i16::MIN,
            humidity_deci_pct: u16::MAX,
            laeq_centi_db: u16::MAX,
            lafmax_centi_db: u16::MAX,
            lcpeak_centi_db: u16::MAX,
            co2_ppm: u16::MAX,
            illuminance_lux: u32::MAX,
        }
    }

    fn frame() -> Frame {
        Frame {
            node_id: 7,
            counter: 1_766_000_000_000,
            reading: Reading {
                timestamp_ms: 1_766_000_000_000,
                temperature_centi_c: 1_950,
                humidity_deci_pct: 455,
                laeq_centi_db: 8_210,
                lafmax_centi_db: 9_030,
                lcpeak_centi_db: 11_200,
                co2_ppm: 830,
                illuminance_lux: 420,
            },
        }
    }

    mod wm_sec_02 {
        use super::{FrameError, UnverifiedFrame, frame, key};

        #[test]
        fn frame_signed_by_the_node_verifies_with_its_public_key() {
            let bytes = frame().seal(&key(1));
            let decoded = UnverifiedFrame::decode(bytes.as_bytes()).unwrap();
            assert_eq!(decoded.verify(&key(1).verifying_key()), Ok(frame()));
        }

        #[test]
        fn frame_signed_by_another_key_is_rejected() {
            let bytes = frame().seal(&key(2));
            let decoded = UnverifiedFrame::decode(bytes.as_bytes()).unwrap();
            assert_eq!(decoded.verify(&key(1).verifying_key()), Err(FrameError::BadSignature));
        }

        #[test]
        fn changing_any_byte_breaks_the_signature_or_the_decoding() {
            let bytes = frame().seal(&key(1));
            for i in 0..bytes.as_bytes().len() {
                let mut tampered = bytes.as_bytes().to_vec();
                tampered[i] ^= 0x01;
                let verified = UnverifiedFrame::decode(&tampered).and_then(|f| f.verify(&key(1).verifying_key()));
                assert!(verified.is_err(), "flipping a bit in byte {i} went unnoticed");
            }
        }
    }

    mod wm_perf_05 {
        use super::{Frame, MAX_FRAME_LEN, key, largest_reading};

        #[test]
        fn largest_possible_frame_fits_the_limit() {
            let f = Frame {
                node_id: u32::MAX,
                counter: u64::MAX,
                reading: largest_reading(),
            };
            let len = f.seal(&key(1)).as_bytes().len();
            wm_evidence::record(
                "WM-PERF-05",
                "frame_bytes_max",
                f64::from(u32::try_from(len).unwrap()),
                "wm-shared frame::tests::wm_perf_05",
            )
            .unwrap();
            assert!(len <= MAX_FRAME_LEN, "largest frame is {len} bytes");
        }
    }

    mod wm_sec_06 {
        use super::{FrameError, MAX_FRAME_LEN, UnverifiedFrame};

        #[test]
        fn decoder_refuses_anything_longer_than_a_frame() {
            // One second of 48 kHz 16-bit audio is 96 000 bytes; nothing that size passes the decoder.
            let audio_sized = vec![0u8; 96_000];
            assert_eq!(UnverifiedFrame::decode(&audio_sized).unwrap_err(), FrameError::TooLong);
            assert_eq!(
                UnverifiedFrame::decode(&[0u8; MAX_FRAME_LEN + 1]).unwrap_err(),
                FrameError::TooLong
            );
        }
    }

    mod wm_sec_07 {
        use super::{FrameError, UnverifiedFrame, frame, key};
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn arbitrary_bytes_never_panic_the_decoder(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
                let verified = UnverifiedFrame::decode(&bytes).and_then(|f| f.verify(&key(1).verifying_key()));
                prop_assert!(verified.is_err());
            }
        }

        #[test]
        fn truncated_frame_is_malformed() {
            let bytes = frame().seal(&key(1));
            let short = &bytes.as_bytes()[..bytes.as_bytes().len() - 1];
            assert_eq!(UnverifiedFrame::decode(short).unwrap_err(), FrameError::Malformed);
        }

        #[test]
        fn unknown_version_is_named() {
            let mut bytes = frame().seal(&key(1)).as_bytes().to_vec();
            bytes[0] = 9;
            assert_eq!(
                UnverifiedFrame::decode(&bytes).unwrap_err(),
                FrameError::UnknownVersion(9)
            );
        }
    }

    #[test]
    fn reading_survives_the_round_trip() {
        let bytes = frame().seal(&key(3));
        let back = UnverifiedFrame::decode(bytes.as_bytes())
            .unwrap()
            .verify(&key(3).verifying_key())
            .unwrap();
        assert_eq!(back, frame());
        assert!(bytes.as_bytes().len() <= MAX_FRAME_LEN, "frame too long");
    }
}
