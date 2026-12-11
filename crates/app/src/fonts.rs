//! Fonts from Google Fonts: what was asked for is turned into the name of a family, the
//! family's files are fetched once and kept beside the settings.
//!
//! Nothing here is trusted. A family's name is letters, digits and spaces; requests go
//! to two hosts and no other, over HTTPS; what comes back is bounded in size and has to
//! begin the way a font file begins before it is written to disk under a name made from
//! the hash of its contents.

use std::fs;
use std::path::{Path, PathBuf};

use loftbar_core::state::Failure;
use loftbar_platform::{https_get, sha256};

/// Where a family's style sheet comes from, and where its files do.
const SHEETS: &str = "fonts.googleapis.com";
const FILES: &str = "fonts.gstatic.com";
/// A style sheet is a few hundred bytes for each weight.
const SHEET_LIMIT: usize = 64 * 1024;
/// The largest families (those that write Chinese, Japanese, Korean) run to megabytes.
const FILE_LIMIT: usize = 16 * 1024 * 1024;
/// The weights the interface is written in, and the bold one for families that have
/// nothing between regular and bold: the nearest weight there is gets used.
const WEIGHTS: &str = "400,500,600,700";
const MAX_FILES: usize = 6;
/// The most font files that are read back from the folder they are kept in.
const MAX_KEPT: usize = 64;
const MAX_NAME: usize = 64;

/// The name of the family `asked` means: a link to it on Google Fonts, a link to its
/// style sheet, or the name itself. Only names made of letters, digits and single
/// spaces come out of here, so that a name can be put into a request as it is.
pub fn family_of(asked: &str) -> Option<String> {
    let asked = asked.trim();
    if asked.chars().any(char::is_control) {
        return None;
    }
    let after = |mark: &str| asked.split_once(mark).map(|(_, rest)| rest);
    let in_address = after("fonts.google.com/specimen/").or_else(|| after("fonts.google.com/noto/specimen/")).or_else(|| after("family="));
    let name = match in_address {
        // The name ends where the address goes on to say something else.
        Some(rest) => rest.split(['/', '?', '#', '&', ':', '|', ';']).next().unwrap_or_default().replace("%20", " ").replace('+', " "),
        // Not an address: then all of it is the name, or it is nothing.
        None => asked.to_owned(),
    };
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let readable = name.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
    (!name.is_empty() && name.len() <= MAX_NAME && readable).then_some(name)
}

/// The addresses of font files a style sheet names: only those on the host fonts come
/// from, written with nothing but what such an address is written with, and ending the
/// way a font file's name ends.
pub fn files_in(sheet: &str) -> Vec<String> {
    let prefix = format!("https://{FILES}/");
    let mut paths: Vec<String> = Vec::new();
    for part in sheet.split("url(").skip(1) {
        let address = part.split(')').next().unwrap_or_default().trim().trim_matches(['"', '\'']);
        let Some(path) = address.strip_prefix(&prefix) else { continue };
        let plain = path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'));
        let font = path.ends_with(".ttf") || path.ends_with(".otf");
        if plain && font && !path.contains("..") && path.len() <= 200 && !paths.iter().any(|known| known == path) {
            paths.push(path.to_owned());
        }
    }
    paths.truncate(MAX_FILES);
    paths
}

/// Whether the bytes begin the way a TrueType or OpenType font, or a collection of
/// them, begins.
fn is_font(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")) && bytes.len() > 512
}

/// Fetches the family `asked` means and keeps its files in `dir`. Returns the files.
pub fn fetch(asked: &str, dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let family = family_of(asked).ok_or(Failure::NotAFont)?;
    let sheet = https_get(SHEETS, &format!("/css?family={}:{WEIGHTS}", family.replace(' ', "+")), SHEET_LIMIT)
        .map_err(|_| Failure::FontNotFetched)?;
    let wanted = files_in(&String::from_utf8_lossy(&sheet));
    if wanted.is_empty() {
        return Err(Failure::FontNotFetched);
    }
    fs::create_dir_all(dir).map_err(|_| Failure::Denied)?;
    let mut kept = Vec::new();
    for path in wanted {
        let bytes = https_get(FILES, &format!("/{path}"), FILE_LIMIT).map_err(|_| Failure::FontNotFetched)?;
        if !is_font(&bytes) {
            return Err(Failure::FontNotFetched);
        }
        kept.push(keep(&bytes, dir)?);
    }
    Ok(kept)
}

/// Keeps a font file under a name made from the hash of its contents: the same file is
/// kept once, and nothing a server said has a part in the name.
fn keep(bytes: &[u8], dir: &Path) -> Result<PathBuf, Failure> {
    let hash = sha256(bytes).map_err(|_| Failure::FontNotFetched)?;
    let name: String = hash.iter().take(8).map(|byte| format!("{byte:02x}")).collect();
    let path = dir.join(format!("{name}.ttf"));
    if !path.exists() {
        let staging = path.with_extension("tmp");
        fs::write(&staging, bytes).and_then(|()| fs::rename(&staging, &path)).map_err(|_| Failure::Denied)?;
    }
    Ok(path)
}

/// The font files kept in `dir`, by the names `keep` gives them.
pub fn kept(dir: &Path) -> Vec<PathBuf> {
    let Ok(items) = fs::read_dir(dir) else { return Vec::new() };
    let ours = |path: &PathBuf| {
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let hex = stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        hex && path.extension().is_some_and(|ext| ext == "ttf") && path.is_file()
    };
    let mut files: Vec<PathBuf> = items.flatten().map(|item| item.path()).filter(ours).take(MAX_KEPT).collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::TempDir;

    #[test]
    fn a_family_is_named_by_a_link_to_it_or_by_its_name() {
        let named = |asked: &str| family_of(asked);
        assert_eq!(named("https://fonts.google.com/specimen/Open+Sans").as_deref(), Some("Open Sans"));
        assert_eq!(named("  https://fonts.google.com/specimen/Inter/about?query=inter  ").as_deref(), Some("Inter"));
        assert_eq!(named("fonts.google.com/noto/specimen/Noto+Sans+JP").as_deref(), Some("Noto Sans JP"));
        assert_eq!(named("https://fonts.googleapis.com/css2?family=Roboto+Mono:wght@400;700&display=swap").as_deref(), Some("Roboto Mono"));
        assert_eq!(named("https://fonts.googleapis.com/css?family=PT%20Sans|Lora").as_deref(), Some("PT Sans"));
        assert_eq!(named("https://fonts.google.com/share?selection.family=Rubik:ital,wght@0,300").as_deref(), Some("Rubik"));
        assert_eq!(named("  IBM   Plex  Sans ").as_deref(), Some("IBM Plex Sans"));
    }

    #[test]
    fn what_is_not_a_family_is_not_sent_anywhere() {
        for asked in [
            "",
            "https://example.com/specimen/Inter",
            "https://fonts.google.com/",
            "C:\\Windows\\Fonts\\arial.ttf",
            "Inter&family=../../x",
            "Inter\r\nHost: example.com",
            "Шрифт",
            "a/b",
        ] {
            assert_eq!(family_of(asked), None, "{asked:?}");
        }
        assert_eq!(family_of(&"x".repeat(65)), None);
        assert_eq!(family_of("https://fonts.google.com/specimen/Inter%0d%0aHost"), None, "an escape is not part of a name");
    }

    #[test]
    fn only_font_files_on_the_fonts_host_are_taken_from_a_style_sheet() {
        let sheet = "
            @font-face { font-weight: 400; src: url(https://fonts.gstatic.com/s/inter/v13/abc-DEF_1.ttf) format('truetype'); }
            @font-face { font-weight: 500; src: url('https://fonts.gstatic.com/s/inter/v13/abc-DEF_2.ttf') format('truetype'); }
            @font-face { font-weight: 500; src: url(https://fonts.gstatic.com/s/inter/v13/abc-DEF_2.ttf); }
            @font-face { src: url(https://example.com/evil.ttf); }
            @font-face { src: url(http://fonts.gstatic.com/s/plain.ttf); }
            @font-face { src: url(https://fonts.gstatic.com/s/../../etc/passwd.ttf); }
            @font-face { src: url(https://fonts.gstatic.com/s/inter/v13/page.woff2); }
            @font-face { src: url(https://fonts.gstatic.com/s/a.ttf?x=1); }
            @font-face { src: url(https://fonts.gstatic.com.example.com/s/a.ttf); }
        ";
        assert_eq!(files_in(sheet), ["s/inter/v13/abc-DEF_1.ttf", "s/inter/v13/abc-DEF_2.ttf"]);
        let many: String = (0..20).map(|n| format!("url(https://fonts.gstatic.com/s/f{n}.ttf) ")).collect();
        assert_eq!(files_in(&many).len(), MAX_FILES);
        assert!(files_in("no addresses here").is_empty());
    }

    #[test]
    fn a_font_is_kept_once_under_the_hash_of_its_contents() {
        let tmp = TempDir::new("fonts-kept");
        let mut font = vec![0, 1, 0, 0];
        font.resize(600, 7);
        assert!(is_font(&font) && !is_font(b"<html>not a font</html>") && !is_font(&font[..100]));
        let first = keep(&font, tmp.path()).expect("kept");
        assert_eq!(keep(&font, tmp.path()).expect("kept again"), first);
        fs::write(tmp.path().join("notes.txt"), "not ours").expect("written");
        fs::write(tmp.path().join("arial.ttf"), "not ours either").expect("written");
        assert_eq!(kept(tmp.path()), vec![first], "only what was kept here is read back");
        assert!(kept(&tmp.path().join("nowhere")).is_empty());
    }
}
