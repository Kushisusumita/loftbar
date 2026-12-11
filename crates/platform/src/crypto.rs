//! The two pieces of cryptography an update needs, both done by Windows itself: a
//! SHA-256 digest and the check of an ECDSA P-256 signature.

use windows::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE,
    BCRYPT_SHA256_ALG_HANDLE, BCryptDestroyKey, BCryptHash, BCryptImportKeyPair, BCryptVerifySignature,
};

use crate::error::{Error, Result};

/// A P-256 public key: the point's X then Y, 32 bytes each.
pub type PublicKey = [u8; 64];
/// An ECDSA P-256 signature: R then S, 32 bytes each.
pub type Signature = [u8; 64];

pub fn sha256(data: &[u8]) -> Result<[u8; 32]> {
    let mut digest = [0u8; 32];
    // SAFETY: both buffers are slices that outlive the call; the algorithm handle is a
    // constant the system provides.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut digest) };
    if status.is_ok() { Ok(digest) } else { Err(Error::new("the system could not compute a SHA-256 digest")) }
}

/// Whether `signature` is `key`'s signature of the SHA-256 digest of `message`.
/// Anything that goes wrong on the way counts as "no".
pub fn verify(key: &PublicKey, message: &[u8], signature: &Signature) -> bool {
    let Ok(digest) = sha256(message) else { return false };
    // The key as Windows wants it: a header naming the curve and the coordinate size,
    // then the two coordinates.
    let mut blob = Vec::with_capacity(8 + key.len());
    blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(key);
    let mut handle = BCRYPT_KEY_HANDLE::default();
    // SAFETY: every buffer is a slice that outlives its call; the key handle is
    // destroyed exactly once, and only if the import produced one.
    unsafe {
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut handle, &blob, 0).is_err() {
            return false;
        }
        let verdict = BCryptVerifySignature(handle, None, &digest, signature, BCRYPT_FLAGS(0));
        let _ = BCryptDestroyKey(handle);
        verdict.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex<const N: usize>(text: &str) -> [u8; N] {
        let mut out = [0u8; N];
        for (byte, pair) in out.iter_mut().zip(text.as_bytes().chunks(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair).expect("ascii"), 16).expect("hex");
        }
        out
    }

    #[test]
    fn sha256_matches_the_published_digests() {
        assert_eq!(sha256(b"abc").expect("digest"), hex("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        assert_eq!(sha256(b"").expect("digest"), hex("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
    }

    // RFC 6979, appendix A.2.5: P-256, SHA-256, message "sample".
    const KEY: &str =
        "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb67903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299";
    const SIGNATURE: &str =
        "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";

    #[test]
    fn a_genuine_signature_is_accepted() {
        assert!(verify(&hex(KEY), b"sample", &hex(SIGNATURE)));
    }

    #[test]
    fn a_changed_message_signature_or_key_is_refused() {
        let (key, signature) = (hex::<64>(KEY), hex::<64>(SIGNATURE));
        assert!(!verify(&key, b"sample!", &signature));
        let mut forged = signature;
        forged[63] ^= 1;
        assert!(!verify(&key, b"sample", &forged));
        let mut other = key;
        other[0] ^= 1;
        assert!(!verify(&other, b"sample", &signature), "a point that is not on the curve, or another key");
        assert!(!verify(&[0; 64], b"sample", &[0; 64]));
    }
}
