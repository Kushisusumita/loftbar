//! Finding and installing a new version.
//!
//! A release publishes its executable, a small manifest naming the version and the
//! executable's SHA-256, and a signature of the manifest. Nothing fetched is trusted
//! for where it came from: the manifest counts only if the key built into this program
//! signed it, the version only if it is newer than the one running, and the executable
//! only if it hashes to what the manifest says. Whoever controls the download server or
//! the connection can at worst keep an update from arriving.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use loftbar_core::release::{Manifest, Version, signature_from_der};
use loftbar_platform::{PublicKey, https_get, sha256, verify};

/// The manifest and its signature are two of the files of every release; this is where
/// GitHub hands out those of the latest one. Where they come from proves nothing: the
/// manifest is believed for its signature alone.
const MANIFEST_HOST: &str = "github.com";
const MANIFEST: &str = "/Kushisusumita/loftbar/releases/latest/download/update.toml";
const SIGNATURE: &str = "/Kushisusumita/loftbar/releases/latest/download/update.toml.sig";
const DOWNLOAD_HOST: &str = "github.com";
const RELEASES: &str = "/Kushisusumita/loftbar/releases/download";
const EXECUTABLE: &str = "loftbar.exe";
/// Where the installer lists the program for Windows; see `installer/loftbar.iss`.
pub const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{6F3D9B52-41C7-4E0B-9A5E-2D7C8B1F0A63}_is1";
/// A DER signature of two 32-byte numbers is at most 72 bytes.
const MAX_SIGNATURE: usize = 128;
/// How long a quiet "nothing new" stays good enough.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The public half of the key releases are signed with: the point's X then Y, written
/// in `release.pub` beside this crate's manifest, where the release workflow compares
/// it with the key it is about to sign with. The private half exists only as a secret
/// of that workflow.
const RELEASE_KEY: PublicKey = key_from_hex(include_str!("../release.pub"));

/// Reads the key at compile time: a file that is not 128 lowercase hexadecimal digits
/// does not build.
const fn key_from_hex(text: &str) -> PublicKey {
    const fn digit(byte: u8) -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => panic!("the release key is written in lowercase hexadecimal"),
        }
    }
    let digits = text.as_bytes();
    assert!(digits.len() >= 128, "the release key is 64 bytes long");
    let mut key = [0u8; 64];
    let mut at = 0;
    while at < key.len() {
        key[at] = digit(digits[2 * at]) << 4 | digit(digits[2 * at + 1]);
        at += 1;
    }
    key
}

/// Why an update did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// The release could not be fetched; the detail is the system's own account of it.
    Network(String),
    /// What was fetched is not what the release key signed.
    Untrusted,
    /// The program's folder cannot be written to.
    NoWriteAccess,
    /// The application is closing; nothing was changed.
    Closing,
}

/// The manifest in `text`, if `signature` (as a signing tool wrote it) is `key`'s
/// signature of exactly these bytes.
fn trusted_manifest(key: &PublicKey, text: &[u8], signature: &[u8]) -> Result<Manifest, UpdateError> {
    let signature = signature_from_der(signature).ok_or(UpdateError::Untrusted)?;
    if !verify(key, text, &signature) {
        return Err(UpdateError::Untrusted);
    }
    std::str::from_utf8(text).ok().and_then(Manifest::parse).ok_or(UpdateError::Untrusted)
}

fn fetch(host: &str, path: &str, limit: usize) -> Result<Vec<u8>, UpdateError> {
    https_get(host, path, limit).map_err(|error| UpdateError::Network(error.to_string()))
}

/// Asks for the latest release. `Some` if it is genuine and newer than `current`.
pub fn check(current: Version) -> Result<Option<Manifest>, UpdateError> {
    let text = fetch(MANIFEST_HOST, MANIFEST, Manifest::MAX_BYTES)?;
    let signature = fetch(MANIFEST_HOST, SIGNATURE, MAX_SIGNATURE)?;
    let manifest = trusted_manifest(&RELEASE_KEY, &text, &signature)?;
    // An older release, however genuine, is never an update: no way back to a version
    // with a hole that has since been closed.
    Ok((manifest.version > current).then_some(manifest))
}

/// Whether `bytes` is the executable `manifest` describes.
fn is_described(manifest: &Manifest, bytes: &[u8]) -> bool {
    bytes.len() as u64 == manifest.size && sha256(bytes).is_ok_and(|digest| digest == manifest.sha256)
}

/// Guards the moment the executable is replaced, so that the application never exits
/// in the middle of it.
#[derive(Clone, Default)]
pub struct Swap {
    busy: Arc<Mutex<()>>,
    closing: Arc<AtomicBool>,
}

impl Swap {
    /// Called when the application is about to exit: waits out a replacement that is
    /// under way and forbids any other from starting.
    pub fn close(&self) {
        self.closing.store(true, Ordering::Release);
        drop(self.busy.lock());
    }

    /// Puts `fresh` in the place of `exe`, keeping the running program beside it as
    /// `.old`: Windows lets a running executable be renamed, not overwritten.
    fn replace(&self, exe: &Path, fresh: &Path) -> Result<(), UpdateError> {
        let old = exe.with_extension("exe.old");
        let _busy = self.busy.lock();
        if self.closing.load(Ordering::Acquire) {
            return Err(UpdateError::Closing);
        }
        let _ = fs::remove_file(&old);
        fs::rename(exe, &old).map_err(|_| UpdateError::NoWriteAccess)?;
        fs::rename(fresh, exe).map_err(|_| {
            // Put the running program back under its own name.
            let _ = fs::rename(&old, exe);
            UpdateError::NoWriteAccess
        })
    }
}

/// Downloads the executable `manifest` describes and puts it in the place of `exe`.
/// The running program goes on as it is; the new one starts with the next launch.
pub fn install(manifest: &Manifest, exe: &Path, swap: &Swap) -> Result<(), UpdateError> {
    let limit = usize::try_from(manifest.size).map_err(|_| UpdateError::Untrusted)?;
    let bytes = fetch(DOWNLOAD_HOST, &format!("{RELEASES}/v{}/{EXECUTABLE}", manifest.version), limit)?;
    if !is_described(manifest, &bytes) {
        return Err(UpdateError::Untrusted);
    }
    let fresh = exe.with_extension("exe.new");
    fs::write(&fresh, &bytes).map_err(|_| UpdateError::NoWriteAccess)?;
    swap.replace(exe, &fresh).inspect_err(|_| {
        let _ = fs::remove_file(&fresh);
    })
}

/// Removes what an earlier update left beside the executable.
pub fn clean_up(exe: &Path) {
    let _ = fs::remove_file(exe.with_extension("exe.old"));
    let _ = fs::remove_file(exe.with_extension("exe.new"));
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Whether a quiet look for updates was made recently enough to skip this one. A clock
/// that has been set back counts as "not recently".
pub fn checked_recently(stamp: &Path) -> bool {
    let last = fs::read_to_string(stamp).ok().and_then(|text| text.trim().parse::<u64>().ok());
    last.is_some_and(|last| now().checked_sub(last).is_some_and(|ago| ago < CHECK_EVERY.as_secs()))
}

/// Notes that a look for updates has just found nothing new.
pub fn mark_checked(stamp: &Path) {
    let _ = fs::write(stamp, now().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::TempDir;

    // Signed with the release key when it was made: the words below, and nothing else.
    const SAMPLE: &[u8] = b"version = \"9.9.9\"\n";
    const SAMPLE_SIGNATURE: &str = "3046022100fc02970a24fc001f9db7565a598d065e3141ed79528db4680201eca502e33669022100f53e399fbb123b4d8769627b2be9634b774b1e30d418d9a6a0c35846b1aff882";

    fn unhex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ascii"), 16).expect("hex")).collect()
    }

    #[test]
    fn the_built_in_key_is_the_one_releases_are_signed_with() {
        let signature = signature_from_der(&unhex(SAMPLE_SIGNATURE)).expect("a DER signature");
        assert!(verify(&RELEASE_KEY, SAMPLE, &signature));
        assert!(!verify(&RELEASE_KEY, b"version = \"9.9.8\"\n", &signature));
    }

    #[test]
    fn a_signed_text_that_is_not_a_manifest_is_still_refused() {
        // Genuine signature, but the text lacks the hash and the size.
        assert_eq!(trusted_manifest(&RELEASE_KEY, SAMPLE, &unhex(SAMPLE_SIGNATURE)), Err(UpdateError::Untrusted));
    }

    #[test]
    fn a_manifest_with_a_wrong_or_broken_signature_is_refused() {
        let manifest = b"version = \"9.9.9\"\nsha256 = \"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\"\nsize = 1\n";
        assert_eq!(trusted_manifest(&RELEASE_KEY, manifest, &unhex(SAMPLE_SIGNATURE)), Err(UpdateError::Untrusted), "signed, but not this");
        assert_eq!(trusted_manifest(&RELEASE_KEY, manifest, b"not a signature"), Err(UpdateError::Untrusted));
        assert_eq!(trusted_manifest(&RELEASE_KEY, manifest, &[]), Err(UpdateError::Untrusted));
    }

    #[test]
    fn an_executable_must_match_the_manifest_in_size_and_hash() {
        let body = b"pretend this is a program";
        let manifest =
            Manifest { version: Version { major: 1, minor: 0, patch: 0 }, sha256: sha256(body).expect("digest"), size: body.len() as u64 };
        assert!(is_described(&manifest, body));
        assert!(!is_described(&manifest, b"pretend this is a prograM"), "same size, other content");
        assert!(!is_described(&manifest, &body[..10]));
        assert!(!is_described(&Manifest { size: 10, ..manifest }, &body[..10]), "a manifest that lies about the size");
    }

    #[test]
    fn the_new_program_takes_the_place_of_the_old_which_is_kept_until_the_next_start() {
        let tmp = TempDir::new("update-swap");
        let exe = tmp.file("loftbar.exe", "old program");
        let fresh = tmp.file("loftbar.exe.new", "new program");
        tmp.file("loftbar.exe.old", "left by an update before");
        Swap::default().replace(&exe, &fresh).expect("replaced");
        assert_eq!(fs::read_to_string(&exe).expect("exe"), "new program");
        assert_eq!(fs::read_to_string(tmp.path().join("loftbar.exe.old")).expect("old"), "old program");
        assert!(!fresh.exists());

        clean_up(&exe);
        assert!(!tmp.path().join("loftbar.exe.old").exists() && exe.exists());
    }

    #[test]
    fn nothing_is_replaced_once_the_application_is_closing() {
        let tmp = TempDir::new("update-closing");
        let exe = tmp.file("loftbar.exe", "old program");
        let fresh = tmp.file("loftbar.exe.new", "new program");
        let swap = Swap::default();
        swap.close();
        assert_eq!(swap.replace(&exe, &fresh), Err(UpdateError::Closing));
        assert_eq!(fs::read_to_string(&exe).expect("exe"), "old program");
    }

    #[test]
    fn a_program_that_cannot_be_replaced_is_left_as_it_was() {
        let tmp = TempDir::new("update-missing");
        let exe = tmp.file("loftbar.exe", "old program");
        let missing = tmp.path().join("loftbar.exe.new");
        assert_eq!(Swap::default().replace(&exe, &missing), Err(UpdateError::NoWriteAccess));
        assert_eq!(fs::read_to_string(&exe).expect("exe"), "old program", "back under its own name");
    }

    #[test]
    fn a_quiet_check_is_skipped_for_a_day_after_one_that_found_nothing() {
        let tmp = TempDir::new("update-stamp");
        let stamp = tmp.path().join("update-check");
        assert!(!checked_recently(&stamp), "never checked");
        mark_checked(&stamp);
        assert!(checked_recently(&stamp));
        fs::write(&stamp, (now() - CHECK_EVERY.as_secs() - 60).to_string()).expect("write");
        assert!(!checked_recently(&stamp), "a day has passed");
        fs::write(&stamp, (now() + 3600).to_string()).expect("write");
        assert!(!checked_recently(&stamp), "a stamp from the future is not trusted");
        fs::write(&stamp, "rubbish").expect("write");
        assert!(!checked_recently(&stamp));
    }

    /// Asks GitHub itself, so it is run by hand: `cargo test -p loftbar -- --ignored latest_release`.
    #[test]
    #[ignore = "needs the network"]
    fn the_latest_release_is_found_and_believed_where_releases_are_kept() {
        let oldest = Version::parse("0.0.1").expect("a version");
        let found = check(oldest).expect("an answer from GitHub").expect("a release newer than 0.0.1");
        assert!(found.version > oldest && found.size > 0, "{:?}", found.version);
    }
}
