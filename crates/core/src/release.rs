//! What a release says about itself, and how that is read. Everything here is plain
//! parsing: whether the words can be believed is decided by a signature, elsewhere.

use std::fmt;

use serde::Deserialize;

/// A release number: `1.4.2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Reads `1.4.2`, with or without a leading `v`. Each part is one to five digits,
    /// so that nothing read here can be anything but a number once it is written back.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            let part = parts.next()?;
            let digits = (1..=5).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten()
        };
        let version = Self { major: number()?, minor: number()?, patch: number()? };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The description published beside a release: which version it is and what its
/// executable must hash to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub sha256: [u8; 32],
    /// Size of the executable in bytes.
    pub size: u64,
}

#[derive(Deserialize)]
struct RawManifest {
    version: String,
    sha256: String,
    size: u64,
}

impl Manifest {
    /// No manifest is anywhere near this long; a longer one is not read.
    pub const MAX_BYTES: usize = 4096;
    /// The largest executable an update may be.
    pub const MAX_SIZE: u64 = 64 * 1024 * 1024;

    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > Self::MAX_BYTES {
            return None;
        }
        let raw: RawManifest = toml::from_str(text).ok()?;
        let manifest = Self { version: Version::parse(&raw.version)?, sha256: unhex(&raw.sha256)?, size: raw.size };
        (1..=Self::MAX_SIZE).contains(&manifest.size).then_some(manifest)
    }
}

/// Reads exactly `N` bytes written as hexadecimal digits.
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != 2 * N || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0u8; N];
    for (byte, pair) in out.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

/// Turns an ECDSA P-256 signature from the form signing tools write (ASN.1 DER: a
/// sequence of two integers) into the form verifiers take: R then S, 32 bytes each.
pub fn signature_from_der(der: &[u8]) -> Option<[u8; 64]> {
    /// Splits off one DER element with the given tag: its content, and what follows it.
    fn element(input: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
        let (&found, rest) = input.split_first()?;
        let (&length, rest) = rest.split_first()?;
        // Lengths of 128 and more use a longer form that no P-256 signature needs.
        (found == tag && length < 0x80 && rest.len() >= usize::from(length)).then(|| rest.split_at(usize::from(length)))
    }
    /// A non-negative integer of at most 32 bytes, padded to 32.
    fn scalar(integer: &[u8]) -> Option<[u8; 32]> {
        let (&first, _) = integer.split_first()?;
        if first & 0x80 != 0 {
            return None; // Negative.
        }
        let magnitude = if first == 0 { &integer[1..] } else { integer };
        let mut out = [0u8; 32];
        out.get_mut(32usize.checked_sub(magnitude.len())?..)?.copy_from_slice(magnitude);
        Some(out)
    }
    let (sequence, after) = element(der, 0x30)?;
    let (r, rest) = element(sequence, 0x02)?;
    let (s, tail) = element(rest, 0x02)?;
    if !after.is_empty() || !tail.is_empty() {
        return None;
    }
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&scalar(r)?);
    out[32..].copy_from_slice(&scalar(s)?);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32, patch: u32) -> Version {
        Version { major, minor, patch }
    }

    #[test]
    fn versions_are_read_with_or_without_the_v() {
        assert_eq!(Version::parse("1.4.2"), Some(v(1, 4, 2)));
        assert_eq!(Version::parse("v0.10.0"), Some(v(0, 10, 0)));
        assert_eq!(Version::parse(crate::VERSION).map(|version| version.to_string()).as_deref(), Some(crate::VERSION));
    }

    #[test]
    fn what_is_not_three_plain_numbers_is_not_a_version() {
        for text in
            ["", "1.2", "1.2.3.4", "1.2.x", "1..3", "1.2.3-beta", " 1.2.3", "1.2.+3", "1.2.-3", "1.2.123456", "vv1.2.3", "1.2.3/../x"]
        {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(1, 2, 3) == v(1, 2, 3) && v(1, 2, 4) > v(1, 2, 3));
    }

    const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn a_manifest_names_the_version_the_hash_and_the_size() {
        let manifest = Manifest::parse(&format!("version = \"1.4.2\"\nsha256 = \"{HASH}\"\nsize = 1048576\n")).expect("valid");
        assert_eq!((manifest.version, manifest.size), (v(1, 4, 2), 1_048_576));
        assert_eq!((manifest.sha256[0], manifest.sha256[31]), (0xe3, 0x55));
    }

    #[test]
    fn a_manifest_with_anything_wrong_is_no_manifest() {
        let with = |version: &str, hash: &str, size: &str| format!("version = \"{version}\"\nsha256 = \"{hash}\"\nsize = {size}\n");
        assert!(Manifest::parse(&with("1.4.2", HASH, "1048576")).is_some());
        assert!(Manifest::parse(&with("latest", HASH, "1048576")).is_none());
        assert!(Manifest::parse(&with("1.4.2", &HASH[2..], "1048576")).is_none(), "a short hash");
        assert!(Manifest::parse(&with("1.4.2", &HASH.replace('e', "g"), "1048576")).is_none(), "not hexadecimal");
        assert!(Manifest::parse(&with("1.4.2", HASH, "0")).is_none());
        assert!(Manifest::parse(&with("1.4.2", HASH, "99999999999")).is_none(), "larger than any update");
        assert!(Manifest::parse(&with("1.4.2", HASH, "-5")).is_none());
        assert!(Manifest::parse("version = \"1.4.2\"").is_none(), "fields missing");
        assert!(Manifest::parse(&format!("{}#{}", with("1.4.2", HASH, "1"), "x".repeat(Manifest::MAX_BYTES))).is_none(), "too long");
    }

    // The signature of RFC 6979, appendix A.2.5, as a signing tool would write it.
    const R: &str = "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716";
    const S: &str = "f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";

    fn der(r: &[u8], s: &[u8]) -> Vec<u8> {
        let integer = |value: &[u8]| [&[0x02, value.len() as u8], value].concat();
        let body = [integer(r), integer(s)].concat();
        [&[0x30, body.len() as u8], body.as_slice()].concat()
    }

    fn bytes(hex: &str) -> Vec<u8> {
        unhex::<32>(hex).expect("hex").to_vec()
    }

    #[test]
    fn a_der_signature_becomes_r_then_s() {
        // Both numbers have their top bit set, so DER leads each with a zero byte.
        let signature =
            signature_from_der(&der(&[&[0], bytes(R).as_slice()].concat(), &[&[0], bytes(S).as_slice()].concat())).expect("valid");
        assert_eq!(signature[..32], bytes(R)[..]);
        assert_eq!(signature[32..], bytes(S)[..]);
    }

    #[test]
    fn short_numbers_are_padded_on_the_left() {
        let signature = signature_from_der(&der(&[0x01, 0x02], &[0x7f])).expect("valid");
        assert_eq!((signature[30], signature[31], signature[63]), (1, 2, 0x7f));
        assert!(signature[..30].iter().chain(&signature[32..63]).all(|byte| *byte == 0));
    }

    #[test]
    fn malformed_signatures_are_refused() {
        let good = der(&[0x01], &[0x02]);
        assert!(signature_from_der(&good).is_some());
        assert!(signature_from_der(&[]).is_none());
        assert!(signature_from_der(&good[..good.len() - 1]).is_none(), "cut short");
        assert!(signature_from_der(&[good.as_slice(), &[0]].concat()).is_none(), "something after the end");
        assert!(signature_from_der(&der(&[0x80], &[0x02])).is_none(), "a negative number");
        assert!(signature_from_der(&der(&[], &[0x02])).is_none(), "an empty number");
        assert!(signature_from_der(&der(&[1; 33], &[0x02])).is_none(), "a number too large for the curve");
        assert!(signature_from_der(&[0x31, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02]).is_none(), "not a sequence");
        assert!(signature_from_der(&[0x30, 0x81, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02]).is_none(), "a long-form length");
    }
}
