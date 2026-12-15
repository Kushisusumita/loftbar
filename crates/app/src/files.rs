//! File operations behind the panel. Everything here runs on the worker thread.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use loftbar_core::config::{Config, Order};
use loftbar_core::model::{DirId, Entry, EntryKind, ICON_SOURCES, MAX_PICTURES, NO_SIZE, PICTURE_EXTS, is_picture_name, sort_entries};
use loftbar_core::names::{ItemName, split_ext, unique_name};
use loftbar_core::state::{Failure, Found, is_within};
use loftbar_core::update::SIZES_AT_ONCE;
use serde::Deserialize;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// A folder window is not a file manager: past this many entries the rest is left to
/// the search.
pub const LIST_LIMIT: usize = 20_000;
/// The most a search hands back. It looks level by level, so what lies nearest the
/// folder is found first, and that is what is kept.
pub const FOUND_LIMIT: usize = 2000;
/// Entries a search looks at before it gives the rest up.
pub const SEARCH_SCAN_LIMIT: usize = 500_000;
/// Levels below the folder a search goes down.
pub const SEARCH_DEPTH: usize = 32;
/// Seconds between 1601, where Windows counts file times from, and 1970.
const EPOCH_GAP: u64 = 11_644_473_600;
/// Entries looked at in one directory before the count is given up as "at least this
/// many". It bounds the memory and the time one enormous directory can take.
pub const SCAN_LIMIT: usize = 200_000;

/// A failure, as the kind of thing that went wrong. The words are chosen where it is
/// shown, in the user's language.
pub fn explain(error: &io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::NotFound => Failure::NotFound,
        io::ErrorKind::PermissionDenied => Failure::Denied,
        io::ErrorKind::AlreadyExists => Failure::Exists,
        io::ErrorKind::InvalidInput => Failure::Refused,
        _ => Failure::Other(error.to_string()),
    }
}

fn refuse(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason.to_owned())
}

/// Joins `name` onto `dir` only if it is a single, well-formed path component.
fn child(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let parsed = ItemName::parse(name).map_err(|_| refuse("not a valid name"))?;
    let mut parts = Path::new(parsed.as_str()).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(dir.join(parsed.as_str())),
        _ => Err(refuse("not a valid name")),
    }
}

/// Whether an entry with these attributes is shown: never one that belongs to the
/// system, and a hidden one only when `hidden` ones are asked for. What Windows keeps
/// for itself stays out of sight either way, as it does in File Explorer when hidden
/// items are shown.
pub fn is_shown(attributes: u32, hidden: bool) -> bool {
    attributes & FILE_ATTRIBUTE_SYSTEM == 0 && (attributes & FILE_ATTRIBUTE_HIDDEN == 0 || hidden)
}

/// A directory that is really there, not a link to one elsewhere: the kind a search
/// walks into.
pub fn is_real_dir(meta: &fs::Metadata) -> bool {
    meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

/// What an entry is shown and ordered by, from what the disk says of it.
pub fn entry_of(name: String, meta: &fs::Metadata) -> Entry {
    // A link to a directory is entered like a directory.
    let dir = meta.is_dir() || meta.file_type().is_symlink_dir();
    let seconds = |file_time: u64| (file_time / 10_000_000).saturating_sub(EPOCH_GAP);
    Entry {
        name,
        kind: if dir { EntryKind::Dir } else { EntryKind::File },
        size: if dir { 0 } else { meta.file_size() },
        zone: loftbar_platform::local_shift(meta.last_write_time()),
        modified: seconds(meta.last_write_time()),
        created: seconds(meta.creation_time()),
        attributes: meta.file_attributes(),
        ..Entry::default()
    }
}

/// What the entry is shown and ordered by. `None` for one that is not shown, and one
/// whose name cannot be written out.
fn see(item: &fs::DirEntry, hidden: bool) -> Option<Entry> {
    let meta = item.metadata().ok()?;
    if !is_shown(meta.file_attributes(), hidden) {
        return None;
    }
    let name = item.file_name().into_string().ok()?;
    Some(entry_of(name, &meta))
}

/// Every visible entry of `dir`, in no order, up to the scan limit; with `hidden`, the
/// hidden ones too.
fn scan(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        if let Some(entry) = see(&item?, hidden) {
            entries.push(entry);
            if entries.len() == SCAN_LIMIT {
                break;
            }
        }
    }
    Ok(entries)
}

/// Gives every entry the name Windows has for its kind. The name goes by the letters
/// after the last dot, so it is asked for once for each kind, and no file is touched.
fn name_kinds(entries: &mut [Entry]) {
    let mut known: HashMap<String, Arc<str>> = HashMap::new();
    for entry in entries {
        let extension = if entry.is_dir() { String::new() } else { split_ext(entry.leaf()).1.to_lowercase() };
        let key = if entry.is_dir() { "\\".to_owned() } else { extension.clone() };
        let name = known.entry(key).or_insert_with(|| loftbar_platform::type_name(&extension, entry.is_dir()).unwrap_or_default().into());
        entry.type_name = Arc::clone(name);
    }
}

/// No picture is wider or taller than this many pixels; a head that says so is not believed.
const MOST_PIXELS: u32 = 1 << 20;
/// A file kept in the cloud and not on this disk: opening it would fetch it.
const NOT_ON_DISK: u32 = 0x0040_0000 | 0x0000_1000;
/// A JPEG is walked from part to part until the one that tells its size; one made of
/// more parts than this is not a picture anyone took.
const JPEG_PARTS: usize = 512;

/// The width and height of a picture, read from the head of its file. Nothing is
/// decoded and nothing is trusted: a fixed few bytes are read, and in a JPEG the
/// lengths of its parts are followed, a bounded number of times. Files that are not on
/// this disk are left alone.
pub fn picture_size(path: &Path, entry: &Entry) -> Option<(u32, u32)> {
    if !entry.tells_its_size() || entry.attributes & NOT_ON_DISK != 0 {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut head = [0u8; 32];
    let mut got = 0;
    while got < head.len() {
        match file.read(&mut head[got..]).ok()? {
            0 => break,
            more => got += more,
        }
    }
    let head = &head[..got];
    let le16 = |at: usize| head.get(at..at + 2).map(|b| u32::from(u16::from_le_bytes([b[0], b[1]])));
    let le32 = |at: usize| head.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let le24 = |at: usize| head.get(at..at + 3).map(|b| u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16);
    let be32 = |at: usize| head.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let size = if head.starts_with(b"\x89PNG\r\n\x1a\n") && head.get(12..16) == Some(b"IHDR".as_slice()) {
        (be32(16)?, be32(20)?)
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        (le16(6)?, le16(8)?)
    } else if head.starts_with(b"BM") {
        // The newer headers keep both as signed numbers; a negative height means the
        // rows run from the top.
        if le32(14)? >= 40 { (le32(18)?, (le32(22)? as i32).unsigned_abs()) } else { (le16(18)?, le16(20)?) }
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()) {
        match head.get(12..16)? {
            b"VP8 " if head.get(23..26) == Some([0x9D, 0x01, 0x2A].as_slice()) => (le16(26)? & 0x3FFF, le16(28)? & 0x3FFF),
            b"VP8L" if head.get(20) == Some(&0x2F) => {
                let bits = le32(21)?;
                ((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        }
    } else if head.starts_with(&[0, 0, 1, 0]) {
        // An icon holds several pictures; the first tells its size, 0 standing for 256.
        let side = |at: usize| head.get(at).map(|b| if *b == 0 { 256 } else { u32::from(*b) });
        (side(6)?, side(7)?)
    } else if head.starts_with(&[0xFF, 0xD8]) {
        jpeg_size(&mut file)?
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Walks the parts of a JPEG to the one that begins the picture itself, which tells
/// its height and width.
fn jpeg_size(file: &mut fs::File) -> Option<(u32, u32)> {
    file.seek(SeekFrom::Start(2)).ok()?;
    for _ in 0..JPEG_PARTS {
        let mut mark = [0u8; 2];
        file.read_exact(&mut mark).ok()?;
        if mark[0] != 0xFF {
            return None;
        }
        // A mark may be padded with more 0xFF before its own byte.
        let mut kind = mark[1];
        while kind == 0xFF {
            let mut next = [0u8; 1];
            file.read_exact(&mut next).ok()?;
            kind = next[0];
        }
        // Parts that are a mark and nothing more.
        if kind == 0x01 || (0xD0..=0xD8).contains(&kind) {
            continue;
        }
        let mut length = [0u8; 2];
        file.read_exact(&mut length).ok()?;
        let length = u16::from_be_bytes(length);
        let begins_picture = (0xC0..=0xCF).contains(&kind) && !matches!(kind, 0xC4 | 0xC8 | 0xCC);
        if begins_picture {
            let mut frame = [0u8; 5];
            file.read_exact(&mut frame).ok()?;
            let (height, width) = (u16::from_be_bytes([frame[1], frame[2]]), u16::from_be_bytes([frame[3], frame[4]]));
            return Some((u32::from(width), u32::from(height)));
        }
        // The end of the picture, or the picture's own data: no size was told.
        if kind == 0xD9 || kind == 0xDA || length < 2 {
            return None;
        }
        file.seek(SeekFrom::Current(i64::from(length) - 2)).ok()?;
    }
    None
}

/// The sizes of the pictures named, each as it lies below `dir`, with the attributes
/// Windows keeps for it. Every name is answered: one whose head tells no size, or that
/// is not on this disk, or that does not lie below `dir`, with [`NO_SIZE`], so that it
/// is not asked again. No more than [`SIZES_AT_ONCE`] are read in one go, whatever is
/// asked: whoever else waits for the disk gets a turn in between.
pub fn picture_sizes(dir: &Path, wanted: Vec<(String, u32)>) -> Vec<(String, (u32, u32))> {
    let sized = wanted.into_iter().take(SIZES_AT_ONCE).map(|(name, attributes)| {
        let entry = Entry { name, attributes, ..Entry::default() };
        // A name is a file below the directory and nothing else: no way up, no drive.
        let below = Path::new(&entry.name).components().all(|part| matches!(part, std::path::Component::Normal(_)));
        let size = if below { picture_size(&dir.join(&entry.name), &entry) } else { None };
        // Proportions are all that is wanted: a size no picture has is no size.
        let size = size.filter(|(width, height)| (1..=MOST_PIXELS).contains(width) && (1..=MOST_PIXELS).contains(height));
        (entry.name, size.unwrap_or(NO_SIZE))
    });
    sized.collect()
}

/// The most of a file that is read for a look at it, and the most lines and the
/// longest line that are shown of that: a look is at the beginning of a text.
const HEAD_BYTES: u64 = 48 * 1024;
const HEAD_LINES: usize = 200;
const HEAD_LINE_CHARS: usize = 400;

/// The first lines of the file at `path`, for a look at it without opening it. Nothing
/// when it is not a file, cannot be read, or is not text: what holds a zero byte is
/// taken for anything but. The bytes are read as UTF-8, or as UTF-16 where the file
/// begins with the mark of it, and only ever shown as text.
pub fn text_head(path: &Path) -> Option<Vec<String>> {
    // A file and nothing else: a pipe or a device would keep the reader waiting.
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(HEAD_BYTES).read_to_end(&mut bytes).ok()?;
    let wide = |pair: fn([u8; 2]) -> u16, bytes: &[u8]| {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|two| pair(*two)).collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes.as_slice() {
        [0xFF, 0xFE, rest @ ..] => wide(u16::from_le_bytes, rest),
        [0xFE, 0xFF, rest @ ..] => wide(u16::from_be_bytes, rest),
        [0xEF, 0xBB, 0xBF, rest @ ..] if !rest.contains(&0) => String::from_utf8_lossy(rest).into_owned(),
        plain if !plain.contains(&0) => String::from_utf8_lossy(plain).into_owned(),
        _ => return None,
    };
    // A letter cut in half where the reading stopped is not shown as a mark of error.
    let text = text.trim_end_matches(char::REPLACEMENT_CHARACTER);
    let shown = |line: &str| {
        let plain: String = line.chars().filter(|c| *c == '\t' || !c.is_control()).take(HEAD_LINE_CHARS + 1).collect();
        let plain = plain.replace('\t', "    ");
        if plain.chars().count() > HEAD_LINE_CHARS {
            plain.chars().take(HEAD_LINE_CHARS).chain(std::iter::once('…')).collect()
        } else {
            plain
        }
    };
    Some(text.lines().take(HEAD_LINES).map(shown).collect())
}

/// What a folder window shows: the first `limit` visible entries in the order asked
/// for, and how many visible entries there are in all.
pub fn list(dir: &Path, limit: usize, order: Order, hidden: bool) -> io::Result<(Vec<Entry>, usize)> {
    let mut entries = scan(dir, hidden)?;
    name_kinds(&mut entries);
    if order.reads_files() {
        entries.iter_mut().for_each(|entry| entry.pixels = picture_size(&dir.join(&entry.name), entry).unwrap_or_default());
    }
    sort_entries(&mut entries, order);
    let total = entries.len();
    entries.truncate(limit);
    Ok((entries, total))
}

/// The visible entries below `dir`, at any depth, whose names hold every word of
/// `query`, whatever the case. Each is named by its path below `dir`. Links to
/// directories are found but not walked into, so a search neither runs in circles nor
/// leaves the folder; nothing is opened, only names are read. Directories that cannot
/// be read are passed over. `None` when `stop` said to give the search up.
///
/// The names are read into a list and the list is searched: see [`crate::index`], which
/// keeps such lists ready from one search to the next. This is a search that keeps
/// nothing, as the tests of what a search finds want it.
#[cfg(test)]
pub fn search(dir: &Path, query: &str, hidden: bool, stop: &dyn Fn() -> bool) -> Option<Vec<Entry>> {
    if query.split_whitespace().next().is_none() {
        return Some(Vec::new());
    }
    let tree = crate::index::Tree::build(dir, hidden, stop)?;
    Some(tree.entries("", query))
}

/// What a look at `dir` finds: how many visible entries it holds, or that it is not
/// there. Whether it is gone or only out of reach is told by its drive: a directory
/// missing from a drive that is there has been deleted or moved away; one on a drive
/// that is not connected may be back with the drive. A directory that is there but
/// cannot be read counts as empty.
pub fn look(dir: &Path, hidden: bool) -> Found {
    match scan(dir, hidden) {
        Ok(entries) => Found::Holds(entries.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let drive = dir.ancestors().last().is_some_and(|root| root != dir && root.is_dir());
            if drive { Found::Gone } else { Found::Unreachable }
        }
        Err(_) => Found::Holds(0),
    }
}

/// Where the directory that used to be at `old` is now, if it is still on its drive:
/// found by the identity the file system gave it, so a rename or a move by any program
/// is followed. One that lies in the Recycle Bin has been deleted, not moved.
pub fn moved_to(old: &Path, id: DirId) -> Option<PathBuf> {
    // Still where it was: a path can be written in more than one way (a short name, a
    // link on the way), so it is the directory that is compared, not the spelling.
    if loftbar_platform::dir_id(old) == Some(id) {
        return None;
    }
    let found = loftbar_platform::dir_by_id(old, id)?;
    let recycled = found.components().any(|part| part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"));
    (found.is_absolute() && !recycled && found.is_dir()).then_some(found)
}

/// The settings in the file at `path`, if it is a settings file of a believable size.
pub fn read_settings(path: &Path) -> Option<Config> {
    let small = fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= Config::MAX_BYTES as u64);
    let text = small.then(|| fs::read_to_string(path).ok()).flatten()?;
    Config::from_toml(&text).ok()
}

/// The folders to put on the panel for things dropped on it: a folder stands for
/// itself, a file for the folder it lies in. Each folder is named once.
pub fn folders_of(dropped: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for path in dropped {
        let folder = match fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => Some(path),
            Ok(_) => path.parent().map(Path::to_path_buf),
            Err(_) => None,
        };
        if let Some(folder) = folder.filter(|f| f.is_absolute() && !folders.contains(f)) {
            folders.push(folder);
        }
    }
    folders
}

/// A name in `dir` that nothing uses yet: `desired`, or `desired (2)` and so on.
pub fn free_name(dir: &Path, desired: &str) -> String {
    unique_name(desired, |candidate| dir.join(candidate).symlink_metadata().is_ok())
}

/// Renames an entry inside `dir`. Never replaces another entry.
pub fn rename(dir: &Path, from: &str, to: &str) -> io::Result<()> {
    let (source, target) = (child(dir, from)?, child(dir, to)?);
    let only_case_differs = from.to_lowercase() == to.to_lowercase();
    if !only_case_differs && target.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(source, target)
}

pub fn make_dir(dir: &Path, name: &str) -> io::Result<()> {
    fs::create_dir(child(dir, name)?)
}

/// Moves `from` into `to_dir`, renaming it if the name is taken there. Returns where it
/// ended up.
pub fn move_into(from: &Path, to_dir: &Path) -> io::Result<PathBuf> {
    let name = from.file_name().and_then(|n| n.to_str()).ok_or_else(|| refuse("not a valid name"))?;
    if is_within(to_dir, from) {
        return Err(refuse("a folder cannot be moved into itself"));
    }
    let target = to_dir.join(free_name(to_dir, name));
    match fs::rename(from, &target) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => carry_across(from, &target).map(|()| target),
        result => result.map(|()| target),
    }
}

/// A move between volumes: copy, and remove the original only once the copy is whole.
/// A crash in between leaves both; it never leaves neither.
fn carry_across(from: &Path, target: &Path) -> io::Result<()> {
    let copied = copy_tree(from, target);
    if copied.is_err() {
        let _ = remove(target);
    }
    copied?;
    remove(from)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        // Copying through a link would duplicate whatever it points at.
        return Err(refuse("links are not carried between volumes"));
    }
    if !meta.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        copy_tree(&item.path(), &to.join(item.file_name()))?;
    }
    Ok(())
}

/// Deletes a file, a link, or a directory with everything in it. Links are removed
/// themselves; what they point at is left alone. Only for what a move across drives has
/// already copied to its new place.
fn remove(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.file_type().is_symlink_dir() {
        fs::remove_dir(path)
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Deletes what is at `path` the one way that can be taken back: into the Windows
/// Recycle Bin. A link is only taken away itself: it holds nothing, and what it points
/// at must stay. Where the Recycle Bin will not take the item, nothing happens to it.
/// Loftbar does not delete the folder its own settings live in, nor any of `kept`, the
/// folders Windows keeps for the user, nor a directory one of those lies in.
pub fn recycle(path: &Path, own_data: &Path, kept: &[PathBuf]) -> io::Result<()> {
    if path.parent().is_none() {
        return Err(refuse("a drive cannot be deleted"));
    }
    if kept.iter().any(|folder| is_within(folder, path)) {
        return Err(refuse("Windows keeps this folder for the user"));
    }
    if is_within(own_data, path) {
        return Err(refuse("Loftbar keeps its own data in this folder"));
    }
    let kind = path.symlink_metadata()?.file_type();
    if kind.is_symlink_dir() {
        fs::remove_dir(path)
    } else if kind.is_symlink() {
        fs::remove_file(path)
    } else {
        loftbar_platform::recycle(path).map_err(|error| io::Error::other(error.to_string()))
    }
}

/// The largest file taken in as a picture.
pub const PICTURE_LIMIT: u64 = 4 * 1024 * 1024;

/// The side, in pixels, of the icon taken out of a program.
const PROGRAM_ICON: u32 = 256;

/// The checksum PNG puts after each of its chunks.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A PNG picture of `width` × `height` pixels, given as red, green, blue and alpha, a
/// byte each, rows from the top. The pixels are stored as they are, not compressed: an
/// icon is small, and this way the format can be written out in a few lines.
fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for line in rgba.chunks_exact(row.max(1)) {
        // Each row begins with the filter it was written with: none.
        raw.push(0);
        raw.extend_from_slice(line);
    }
    // A zlib stream of stored blocks, closed with the Adler-32 of what it holds.
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut data = vec![0x78, 0x01];
    let blocks = raw.chunks(u16::MAX as usize).count().max(1);
    for (at, block) in raw.chunks(u16::MAX as usize).enumerate() {
        let len = block.len() as u16;
        data.push(u8::from(at + 1 == blocks));
        data.extend_from_slice(&len.to_le_bytes());
        data.extend_from_slice(&(!len).to_le_bytes());
        data.extend_from_slice(block);
    }
    data.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let sum = crc32(&out[from..]);
        out.extend_from_slice(&sum.to_be_bytes());
    };
    // Eight bits a channel, colour with alpha, nothing interlaced.
    let header: Vec<u8> = width.to_be_bytes().into_iter().chain(height.to_be_bytes()).chain([8, 6, 0, 0, 0]).collect();
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    out
}

/// The icon of the program (or shortcut) at `source`, as a PNG picture. The shell hands
/// icons out with blue first and colour multiplied by alpha; a PNG wants red first and
/// colour as it is.
fn program_icon(source: &Path) -> io::Result<Vec<u8>> {
    let icon = loftbar_platform::file_icon(source, PROGRAM_ICON, false).ok_or_else(|| refuse("the file has no icon to take"))?;
    let mut rgba = icon.bgra;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        let plain = |channel: u8| (u32::from(channel) * 255).checked_div(alpha).unwrap_or(0).min(255) as u8;
        *pixel = [plain(pixel[2]), plain(pixel[1]), plain(pixel[0]), pixel[3]];
    }
    Ok(png(icon.width, icon.height, &rgba))
}

/// Takes a picture file the user chose into `dir`, the folder their own pictures are
/// kept in, and says under what name. The name is made from the hash of the picture's
/// contents, so the same picture is kept once however often, and from wherever, it is
/// chosen. Only the kinds of picture the program shows are taken, and only up to the
/// size limit; from a program or a shortcut its icon is taken. The file itself is only
/// read, never moved or changed. Needs COM on the calling thread for a program's icon.
pub fn keep_picture(source: &Path, dir: &Path) -> io::Result<String> {
    let kind = source.extension().and_then(|kind| kind.to_str()).map(str::to_lowercase).unwrap_or_default();
    let meta = fs::metadata(source)?;
    let (bytes, kind) = if ICON_SOURCES.contains(&kind.as_str()) && meta.is_file() {
        (program_icon(source)?, "png".to_owned())
    } else if PICTURE_EXTS.contains(&kind.as_str()) && meta.is_file() && (1..=PICTURE_LIMIT).contains(&meta.len()) {
        (fs::read(source)?, kind)
    } else {
        return Err(refuse("not a picture of a usable size, nor a program"));
    };
    if bytes.len() as u64 > PICTURE_LIMIT {
        return Err(refuse("not a picture of a usable size"));
    }
    let digest = loftbar_platform::sha256(&bytes).map_err(|error| io::Error::other(error.to_string()))?;
    let name = format!("{}.{kind}", digest[..8].iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    let kept = dir.join(&name);
    if kept.symlink_metadata().is_err() {
        fs::create_dir_all(dir)?;
        let staging = dir.join(format!("{name}.tmp"));
        fs::write(&staging, &bytes)?;
        fs::rename(&staging, &kept)?;
    }
    Ok(name)
}

/// Deletes one of the user's own pictures from `dir`, the folder they are kept in. Only
/// a name the program itself gives its pictures is taken, so nothing else can be reached
/// through this; a picture that is already gone is no error.
pub fn delete_picture(dir: &Path, name: &str) -> io::Result<()> {
    if !is_picture_name(name) {
        return Err(refuse("not the name of a kept picture"));
    }
    match fs::remove_file(dir.join(name)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The pictures kept in `dir`, by name, in the order they were added.
pub fn pictures(dir: &Path) -> Vec<String> {
    let Ok(items) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(std::time::SystemTime, String)> = items
        .flatten()
        .filter_map(|item| {
            let name = item.file_name().into_string().ok().filter(|name| is_picture_name(name))?;
            let meta = item.metadata().ok().filter(|meta| meta.is_file() && meta.len() <= PICTURE_LIMIT)?;
            Some((meta.modified().unwrap_or(std::time::UNIX_EPOCH), name))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).take(MAX_PICTURES).collect()
}

/// Replaces `path` with `text` in one step: readers see the old file or the new one,
/// never half of either.
pub fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let staging = path.with_extension("tmp");
    fs::write(&staging, text)?;
    fs::rename(&staging, path)
}

/// One line of the index that early builds kept of their own trash.
#[derive(Deserialize)]
struct Kept {
    id: u64,
    name: String,
    origin: PathBuf,
}

#[derive(Default, Deserialize)]
struct KeptIndex {
    #[serde(default)]
    item: Vec<Kept>,
}

/// Early builds kept deleted things in a trash of their own, in `dir`. They are
/// handed over to the Recycle Bin: each first goes back to where it was deleted from,
/// so that the Recycle Bin knows where to restore it to, and is recycled from there.
/// One that will not be recycled stays where it was put back; one that cannot be put
/// back stays in `dir`, which is removed only once it is empty. Nothing is destroyed.
pub fn retire_own_trash(dir: &Path, recycle: &dyn Fn(&Path) -> io::Result<()>) {
    let index = dir.join("index.toml");
    let small = fs::metadata(&index).is_ok_and(|meta| meta.len() <= 4 * 1024 * 1024);
    let text = if small { fs::read_to_string(&index).unwrap_or_default() } else { String::new() };
    let kept: KeptIndex = toml::from_str(&text).unwrap_or_default();
    for item in kept.item {
        let slot = dir.join(item.id.to_string());
        let named = ItemName::parse(&item.name).is_ok_and(|name| name.as_str() == item.name);
        if !named || !item.origin.is_absolute() || slot.join(&item.name).symlink_metadata().is_err() {
            continue;
        }
        let back = fs::create_dir_all(&item.origin).and_then(|()| move_into(&slot.join(&item.name), &item.origin));
        if let Ok(path) = back {
            let _ = recycle(&path);
            let _ = fs::remove_dir(&slot);
        }
    }
    // Only what is empty goes: a slot that still holds something keeps the folder too.
    let _ = fs::remove_file(&index);
    let _ = fs::remove_dir(dir);
}

#[cfg(test)]
pub mod testing {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Keeps COM alive for the whole test run. Windows tears COM down for the process
    /// when the last thread using it lets go, and a thread that is just starting to use
    /// it at that moment can be refused. In the program the threads live as long as it
    /// does; in tests workers come and go all the time, so one thread holds on.
    pub fn keep_com() {
        static KEPT: std::sync::Once = std::sync::Once::new();
        KEPT.call_once(|| {
            let (ready, held) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _com = loftbar_platform::com_apartment();
                let _ = ready.send(());
                loop {
                    std::thread::park();
                }
            });
            let _ = held.recv();
        });
    }

    /// A directory under the system temp folder that removes itself.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new(label: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let unique = format!("loftbar-test-{}-{}-{label}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let path = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&path).expect("temp dir");
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        pub fn file(&self, name: &str, content: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
            std::fs::write(&path, content).expect("write");
            path
        }

        pub fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(&path).expect("dir");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::TempDir;
    use super::*;
    use loftbar_core::config::SortBy;

    #[test]
    fn a_look_at_a_text_is_its_first_lines_and_what_is_not_text_gives_none() {
        let tmp = TempDir::new("head");
        let plain = tmp.file("notes.txt", "первая строка\r\n\tвторая\n\nчетвёртая");
        assert_eq!(text_head(&plain).expect("text"), ["первая строка", "    вторая", "", "четвёртая"]);

        // UTF-16 with its mark, as Notepad wrote it for years, and UTF-8 with one.
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain("привет\nмир".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        std::fs::write(tmp.path().join("wide.txt"), wide).expect("write");
        assert_eq!(text_head(&tmp.path().join("wide.txt")).expect("text"), ["привет", "мир"]);
        std::fs::write(tmp.path().join("marked.txt"), [&[0xEF, 0xBB, 0xBF][..], "строка".as_bytes()].concat()).expect("write");
        assert_eq!(text_head(&tmp.path().join("marked.txt")).expect("text"), ["строка"]);

        // What holds a zero is not text, whatever it is called; nor is a folder, nor what is not there.
        std::fs::write(tmp.path().join("data.txt"), [b'M', b'Z', 0, 3, 0, 0]).expect("write");
        assert_eq!(text_head(&tmp.path().join("data.txt")), None);
        assert_eq!(text_head(&tmp.dir("folder.txt")), None);
        assert_eq!(text_head(&tmp.path().join("nothing.txt")), None);

        // Only the beginning is read, and of it no more than a look takes in.
        let long = tmp.file("long.log", &format!("{}\n", "я".repeat(1000)).repeat(400));
        let head = text_head(&long).expect("text");
        assert!(head.len() <= HEAD_LINES && !head.is_empty());
        assert!(head.iter().all(|line| line.chars().count() <= HEAD_LINE_CHARS + 1));
        assert!(head[0].ends_with('…'), "a line too long is cut and says so");
        // A letter cut in half by the end of what was read is left out, not shown as an error.
        assert!(!head.iter().any(|line| line.contains(char::REPLACEMENT_CHARACTER)));
        // Signs that would move the cursor or ring a bell are not passed on.
        let odd = tmp.file("odd.txt", "a\u{7}b\u{1b}[31mc");
        assert_eq!(text_head(&odd).expect("text"), ["ab[31mc"]);
    }

    fn names(dir: &Path) -> Vec<String> {
        list(dir, LIST_LIMIT, Order::by(SortBy::Name, false), false).expect("listable").0.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn a_listing_puts_folders_first_and_tells_them_from_files() {
        let tmp = TempDir::new("list");
        tmp.file("b.txt", "");
        tmp.file("A.txt", "");
        tmp.dir("zeta");
        let (entries, total) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Name, false), false).expect("listable");
        assert_eq!(total, 3);
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["zeta", "A.txt", "b.txt"]);
        assert!(entries[0].is_dir() && !entries[1].is_dir());
        assert_eq!(look(tmp.path(), false), Found::Holds(3));
    }

    #[test]
    fn a_long_folder_is_cut_short_but_its_whole_count_is_told() {
        let tmp = TempDir::new("list-limit");
        for n in 0..7 {
            tmp.file(&format!("file {n}.txt"), "");
        }
        tmp.dir("zz last by name, first by kind");
        let (entries, total) = list(tmp.path(), 3, Order::by(SortBy::Name, false), false).expect("listable");
        assert_eq!(total, 8);
        let shown: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(shown, ["zz last by name, first by kind", "file 0.txt", "file 1.txt"], "the first of the whole folder, not of a part");
    }

    #[test]
    fn a_listing_knows_sizes_and_dates_and_can_be_ordered_by_them() {
        let tmp = TempDir::new("list-sort");
        tmp.file("small.txt", "1");
        tmp.file("large.txt", "four");
        tmp.dir("folder");
        let (entries, _) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Size, true), false).expect("listable");
        assert!(entries.iter().all(|entry| !entry.type_name.is_empty()), "every entry is told its kind");
        let shown: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.size)).collect();
        assert_eq!(shown, [("folder", 0), ("large.txt", 4), ("small.txt", 1)]);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("after 1970").as_secs();
        for entry in &entries {
            assert!(entry.modified.abs_diff(now) < 3600 && entry.created.abs_diff(now) < 3600, "{entry:?} was made just now");
        }
        // The largest are kept when the folder is cut short, not the first by name.
        let (cut, total) = list(tmp.path(), 2, Order::by(SortBy::Size, true), false).expect("listable");
        assert_eq!((cut.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), total), (vec!["folder", "large.txt"], 3));
    }

    fn found(dir: &Path, query: &str) -> Vec<String> {
        let mut names: Vec<_> = search(dir, query, false, &|| false).expect("not stopped").into_iter().map(|e| e.name).collect();
        names.sort();
        names
    }

    #[test]
    fn a_search_finds_files_and_folders_at_any_depth_whatever_the_case() {
        let tmp = TempDir::new("search");
        tmp.file("Отчёт за год.docx", "");
        tmp.file("notes.txt", "");
        tmp.file("Архив/2024/ОТЧЁТ.xlsx", "");
        tmp.dir("Архив/Отчёты");
        assert_eq!(found(tmp.path(), "отчёт"), ["Архив\\2024\\ОТЧЁТ.xlsx", "Архив\\Отчёты", "Отчёт за год.docx"]);
        assert_eq!(found(tmp.path(), "  ГОД   отчёт "), ["Отчёт за год.docx"], "every word, in any order");
        assert_eq!(found(tmp.path(), "2024"), ["Архив\\2024"]);
        assert!(found(tmp.path(), "нет такого").is_empty() && found(tmp.path(), "   ").is_empty());

        let entries = search(tmp.path(), "отчёты", false, &|| false).expect("not stopped");
        assert!(entries.len() == 1 && entries[0].is_dir());
    }

    #[test]
    fn a_search_leaves_hidden_things_alone_and_does_not_follow_links_out_of_the_folder() {
        let tmp = TempDir::new("search-fence");
        tmp.file("inside/seen.txt", "");
        tmp.file("outside/secret seen.txt", "");
        let hidden = tmp.file("inside/hidden seen.txt", "");
        assert!(std::process::Command::new("attrib").arg("+h").arg(&hidden).status().expect("attrib runs").success());
        let (inside, link) = (tmp.path().join("inside"), tmp.path().join("inside").join("way out"));
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(tmp.path().join("outside")).output();
        assert!(made.expect("mklink runs").status.success(), "a junction needs no special rights");

        assert_eq!(found(&inside, "seen"), ["seen.txt"], "neither the hidden file nor the one behind the link");
        assert_eq!(found(&inside, "way"), ["way out"], "the link itself is found");
        assert!(std::fs::remove_dir(&link).is_ok(), "the junction is removed, not what it points at");
    }

    #[test]
    fn a_search_gives_up_when_told_to_and_passes_over_what_it_cannot_read() {
        let tmp = TempDir::new("search-stop");
        tmp.file("a/b/c.txt", "");
        assert_eq!(search(tmp.path(), "c", false, &|| true), None);
        assert_eq!(search(&tmp.path().join("no such folder"), "c", false, &|| false), Some(Vec::new()));
    }

    #[test]
    fn a_link_is_deleted_itself_and_what_it_points_at_stays() {
        let tmp = TempDir::new("recycle-link");
        let kept = tmp.file("target/kept.txt", "still here");
        let link = tmp.path().join("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(tmp.path().join("target")).output();
        assert!(made.expect("mklink runs").status.success());
        recycle(&link, &tmp.path().join("data"), &[]).expect("a link is removed");
        assert!(link.symlink_metadata().is_err(), "the link is gone");
        assert_eq!(fs::read_to_string(kept).expect("readable"), "still here");
    }

    #[test]
    fn a_drive_what_is_not_there_and_loftbars_own_data_are_not_deleted() {
        let tmp = TempDir::new("recycle-refused");
        let data = tmp.dir("home/data");
        let kept = [tmp.path().join("Desktop")];
        let refused = |path: &Path| recycle(path, &data, &kept).map_err(|error| explain(&error));
        assert_eq!(refused(Path::new("C:\\")), Err(Failure::Refused));
        assert_eq!(refused(&tmp.path().join("home")), Err(Failure::Refused), "the settings live inside it");
        assert_eq!(refused(&data), Err(Failure::Refused));
        assert_eq!(refused(&tmp.path().join("nothing here")), Err(Failure::NotFound));
        assert!(data.is_dir());
        // A folder Windows keeps for the user, and whatever it lies in, stay where they are.
        let desktop = tmp.dir("Desktop");
        tmp.file("Desktop/note.txt", "kept");
        assert_eq!(refused(&desktop), Err(Failure::Refused));
        assert_eq!(refused(tmp.path()), Err(Failure::Refused), "the desktop lies in it");
        assert!(desktop.join("note.txt").is_file());
    }

    #[test]
    fn the_trash_of_older_versions_is_handed_over_from_where_things_were_deleted() {
        let tmp = TempDir::new("old-trash");
        let trash = tmp.dir("data/trash");
        let origin = tmp.dir("Docs");
        tmp.file("data/trash/3/report.txt", "old");
        tmp.file("data/trash/4/gone.txt", "listed nowhere else");
        tmp.file("Docs/report.txt", "new one with the same name");
        let index = format!(
            "[[item]]\nid = 3\nname = \"report.txt\"\norigin = '{0}'\n\n[[item]]\nid = 9\nname = \"..\"\norigin = '{0}'\n\n[[item]]\nid = 4\nname = \"gone.txt\"\norigin = 'relative'\n",
            origin.display()
        );
        tmp.file("data/trash/index.toml", &index);

        let recycled = std::cell::RefCell::new(Vec::new());
        retire_own_trash(&trash, &|path| {
            recycled.borrow_mut().push(path.to_owned());
            Ok(())
        });
        assert_eq!(*recycled.borrow(), [origin.join("report (2).txt")], "recycled from its old home, under a free name");
        assert_eq!(fs::read_to_string(origin.join("report.txt")).expect("untouched"), "new one with the same name");
        assert!(trash.join("4").join("gone.txt").exists(), "what the index does not rightly name is left alone");
        assert!(trash.is_dir() && !trash.join("3").exists() && !trash.join("index.toml").exists());

        // With nothing left in it the folder goes too; a second run finds nothing to do.
        fs::remove_dir_all(trash.join("4")).expect("removed");
        retire_own_trash(&trash, &|_| panic!("nothing is left to recycle"));
        assert!(!trash.exists());
        retire_own_trash(&trash, &|_| panic!("nothing is left to recycle"));
    }

    #[test]
    fn a_directory_renamed_or_moved_is_found_again_and_a_deleted_one_is_not() {
        let tmp = TempDir::new("moved");
        let (old, new) = (tmp.dir("old"), tmp.path().join("elsewhere").join("new"));
        tmp.dir("elsewhere");
        // A drive that gives directories no lasting identity has nothing to follow.
        let Some(id) = loftbar_platform::dir_id(&old) else { return };
        assert_eq!(moved_to(&old, id), None, "it has not gone anywhere");
        fs::rename(&old, &new).expect("moved");
        // The system names the place in full, which need not be how the test wrote it:
        // what counts is that it is the same directory, under its new name.
        let found = moved_to(&old, id).expect("followed");
        assert_eq!(found.file_name(), new.file_name());
        assert_eq!(loftbar_platform::dir_id(&found), Some(id));
        fs::remove_dir(&new).expect("removed");
        assert_eq!(moved_to(&old, id), None);
    }

    #[test]
    fn a_kept_picture_is_deleted_by_its_name_and_nothing_else_can_be() {
        let tmp = TempDir::new("pictures-deleted");
        let kept = tmp.path().join("data").join("icons");
        let chosen = tmp.file("downloads/logo.png", "pixels");
        let name = keep_picture(&chosen, &kept).expect("taken in");
        let settings = tmp.file("data/config.toml", "settings");

        for outside in ["..\\config.toml", "../config.toml", "config.toml", ""] {
            assert!(delete_picture(&kept, outside).is_err(), "{outside:?}");
        }
        assert!(settings.is_file() && kept.join(&name).is_file(), "nothing was touched");

        delete_picture(&kept, &name).expect("deleted");
        assert!(!kept.join(&name).exists() && pictures(&kept).is_empty());
        assert!(chosen.is_file(), "the file the user once chose is not ours to delete");
        delete_picture(&kept, &name).expect("gone already: nothing to complain of");
    }

    #[test]
    fn a_picture_is_kept_once_however_often_and_from_wherever_it_is_chosen() {
        let tmp = TempDir::new("pictures");
        let kept = tmp.path().join("data").join("icons");
        let first = tmp.file("downloads/Logo.PNG", "the same bytes");
        let again = tmp.file("desktop/copy of logo.png", "the same bytes");
        let other = tmp.file("desktop/other.png", "other bytes");

        let name = keep_picture(&first, &kept).expect("taken in");
        assert!(is_picture_name(&name) && name.ends_with(".png"), "{name}");
        assert_eq!(keep_picture(&again, &kept).expect("taken in"), name, "the same picture under the same name");
        let second = keep_picture(&other, &kept).expect("taken in");
        assert_ne!(second, name);
        assert_eq!(fs::read_dir(&kept).expect("there").count(), 2, "and no copy of a copy");
        assert_eq!(fs::read_to_string(kept.join(&name)).expect("kept"), "the same bytes");
        assert!(first.exists(), "the file the user chose is left where it was");

        let mut listed = pictures(&kept);
        listed.sort();
        let mut expected = vec![name, second];
        expected.sort();
        assert_eq!(listed, expected);
    }

    #[test]
    fn a_programs_icon_is_taken_out_of_it_as_a_picture_windows_can_read() {
        super::testing::keep_com();
        let _com = loftbar_platform::com_apartment();
        let tmp = TempDir::new("pictures-program");
        let kept = tmp.dir("icons");
        // Not Explorer: other tests ask the shell for its icon at the same moment.
        let program = Path::new("C:\\Windows\\regedit.exe");
        let name = keep_picture(program, &kept).expect("the program has an icon");
        assert!(is_picture_name(&name) && name.ends_with(".png"), "{name}");
        let bytes = fs::read(kept.join(&name)).expect("kept");
        assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(keep_picture(program, &kept).expect("again"), name, "the same icon, kept once");
        // Windows itself reads the picture back: it is a real PNG, not just a header.
        let shown = loftbar_platform::file_icon(&kept.join(&name), 64, true).expect("a thumbnail of the kept picture");
        assert!(shown.bgra.as_chunks::<4>().0.iter().filter(|pixel| pixel[3] > 200).count() > 200, "with something drawn in it");
    }

    #[test]
    fn a_png_is_written_as_the_format_says() {
        let picture = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 128]);
        assert_eq!(&picture[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&picture[12..16], b"IHDR");
        assert_eq!(&picture[16..24], &[0, 0, 0, 2, 0, 0, 0, 1], "two pixels wide, one high");
        assert_eq!(&picture[picture.len() - 12..picture.len() - 4], &[0, 0, 0, 0, b'I', b'E', b'N', b'D']);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082, "the checksum every PNG ends with");
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn what_is_not_a_picture_or_is_too_large_is_not_taken_in() {
        let tmp = TempDir::new("pictures-refused");
        let kept = tmp.dir("icons");
        let refused = |path: &Path| keep_picture(path, &kept).map_err(|error| error.kind());
        assert_eq!(refused(&tmp.file("notes.txt", "words")), Err(io::ErrorKind::InvalidInput));
        assert_eq!(refused(&tmp.file("empty.png", "")), Err(io::ErrorKind::InvalidInput));
        assert_eq!(refused(&tmp.dir("folder.png")), Err(io::ErrorKind::InvalidInput));
        assert_eq!(refused(&tmp.file("huge.png", &"x".repeat(PICTURE_LIMIT as usize + 1))), Err(io::ErrorKind::InvalidInput));
        assert_eq!(refused(&tmp.path().join("missing.png")), Err(io::ErrorKind::NotFound));
        // Nothing but pictures kept under their own kind of name is listed.
        tmp.file("icons/notes.txt", "");
        tmp.file("icons/cat.png", "not kept by us");
        assert!(pictures(&kept).is_empty() && pictures(&tmp.path().join("no such folder")).is_empty());
    }

    #[test]
    fn a_dropped_file_stands_for_its_folder_and_a_folder_for_itself() {
        let tmp = TempDir::new("dropped");
        let (a, b) = (tmp.file("docs/a.txt", ""), tmp.file("docs/b.txt", ""));
        let games = tmp.dir("games");
        let folders = folders_of(vec![a, games.clone(), b, tmp.path().join("gone.txt"), "relative".into()]);
        assert_eq!(folders, [tmp.path().join("docs"), games]);
    }

    #[test]
    fn only_a_real_settings_file_is_read_as_settings() {
        let tmp = TempDir::new("settings-file");
        let good = tmp.file("good.toml", "[behavior]\nstretch = true\n");
        assert!(read_settings(&good).is_some_and(|config| config.behavior.stretch));
        assert_eq!(read_settings(&tmp.file("bad.toml", "[look]\ntheme = \"neon\"")), None);
        assert_eq!(read_settings(&tmp.file("huge.toml", &"#".repeat(Config::MAX_BYTES + 1))), None);
        assert_eq!(read_settings(&tmp.dir("folder.toml")), None);
        assert_eq!(read_settings(&tmp.path().join("missing.toml")), None);
    }

    #[test]
    fn hidden_files_are_not_listed() {
        let tmp = TempDir::new("hidden");
        tmp.file("seen.txt", "");
        let hidden = tmp.file("desktop.ini", "");
        let status = std::process::Command::new("attrib").arg("+h").arg(&hidden).status().expect("attrib runs");
        assert!(status.success());
        assert_eq!(names(tmp.path()), ["seen.txt"]);
    }

    #[test]
    fn a_missing_folder_is_an_error_with_a_readable_reason() {
        let tmp = TempDir::new("missing");
        let error = list(&tmp.path().join("nope"), LIST_LIMIT, Order::by(SortBy::Name, false), false).expect_err("no such directory");
        assert_eq!(explain(&error), Failure::NotFound);
        assert_eq!(look(&tmp.path().join("nope"), false), Found::Gone, "not there, which is not the same as empty");
        assert_eq!(
            look(Path::new("Q:\\no such drive 7c1f\\folder"), false),
            Found::Unreachable,
            "nothing can be said about a drive that is away"
        );
    }

    #[test]
    fn rename_changes_the_name_and_keeps_the_content() {
        let tmp = TempDir::new("rename");
        tmp.file("old.txt", "payload");
        rename(tmp.path(), "old.txt", "new.txt").expect("renames");
        assert_eq!(names(tmp.path()), ["new.txt"]);
        assert_eq!(fs::read_to_string(tmp.path().join("new.txt")).expect("readable"), "payload");
    }

    #[test]
    fn rename_never_overwrites_another_entry() {
        let tmp = TempDir::new("clobber");
        tmp.file("a.txt", "a");
        tmp.file("b.txt", "b");
        let error = rename(tmp.path(), "a.txt", "b.txt").expect_err("taken");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(tmp.path().join("b.txt")).expect("readable"), "b");
    }

    #[test]
    fn rename_may_change_only_the_case() {
        let tmp = TempDir::new("case");
        tmp.file("report.txt", "");
        rename(tmp.path(), "report.txt", "Report.TXT").expect("renames");
        assert_eq!(names(tmp.path()), ["Report.TXT"]);
    }

    #[test]
    fn names_that_would_leave_the_folder_are_refused() {
        let tmp = TempDir::new("escape");
        tmp.file("inner/a.txt", "");
        let inner = tmp.path().join("inner");
        for bad in ["..\\stolen.txt", "..", "sub\\a.txt", "C:\\x.txt", "a/b", "NUL"] {
            assert!(rename(&inner, "a.txt", bad).is_err(), "{bad}");
            assert!(make_dir(&inner, bad).is_err(), "{bad}");
        }
        assert_eq!(names(&inner), ["a.txt"]);
        assert_eq!(names(tmp.path()), ["inner"]);
    }

    #[test]
    fn a_new_folder_is_created_once() {
        let tmp = TempDir::new("mkdir");
        make_dir(tmp.path(), "Новая папка").expect("creates");
        assert!(tmp.path().join("Новая папка").is_dir());
        assert_eq!(make_dir(tmp.path(), "Новая папка").expect_err("exists").kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn free_names_skip_what_is_taken() {
        let tmp = TempDir::new("free");
        assert_eq!(free_name(tmp.path(), "a.txt"), "a.txt");
        tmp.file("a.txt", "");
        tmp.file("a (2).txt", "");
        assert_eq!(free_name(tmp.path(), "a.txt"), "a (3).txt");
    }

    #[test]
    fn a_file_moves_into_another_folder() {
        let tmp = TempDir::new("move");
        let from = tmp.file("src/a.txt", "payload");
        let to = tmp.dir("dst");
        let landed = move_into(&from, &to).expect("moves");
        assert_eq!(landed, to.join("a.txt"));
        assert!(!from.exists());
        assert_eq!(fs::read_to_string(landed).expect("readable"), "payload");
    }

    #[test]
    fn a_moved_item_is_renamed_rather_than_replacing_one_already_there() {
        let tmp = TempDir::new("move-taken");
        let from = tmp.file("src/a.txt", "new");
        tmp.file("dst/a.txt", "old");
        let landed = move_into(&from, &tmp.path().join("dst")).expect("moves");
        assert_eq!(landed.file_name().and_then(|n| n.to_str()), Some("a (2).txt"));
        assert_eq!(fs::read_to_string(tmp.path().join("dst/a.txt")).expect("readable"), "old");
    }

    #[test]
    fn a_folder_moves_with_everything_in_it() {
        let tmp = TempDir::new("move-dir");
        tmp.file("src/album/1.jpg", "one");
        tmp.file("src/album/deep/2.jpg", "two");
        let to = tmp.dir("dst");
        let landed = move_into(&tmp.path().join("src/album"), &to).expect("moves");
        assert_eq!(fs::read_to_string(landed.join("deep/2.jpg")).expect("readable"), "two");
        assert!(!tmp.path().join("src/album").exists());
    }

    #[test]
    fn a_folder_cannot_be_moved_into_itself() {
        let tmp = TempDir::new("move-self");
        tmp.file("album/1.jpg", "");
        let album = tmp.path().join("album");
        assert!(move_into(&album, &tmp.dir("album/inner")).is_err());
        assert!(move_into(&album, &album).is_err());
        assert!(album.join("1.jpg").exists());
    }

    #[test]
    fn a_copy_across_volumes_keeps_the_tree_and_refuses_links() {
        let tmp = TempDir::new("copy");
        tmp.file("src/a.txt", "a");
        tmp.file("src/sub/b.txt", "b");
        copy_tree(&tmp.path().join("src"), &tmp.path().join("copy")).expect("copies");
        assert_eq!(fs::read_to_string(tmp.path().join("copy/sub/b.txt")).expect("readable"), "b");
        assert!(tmp.path().join("src/a.txt").exists(), "copying alone removes nothing");
    }

    #[test]
    fn removing_a_folder_takes_its_content_with_it() {
        let tmp = TempDir::new("remove");
        tmp.file("gone/a.txt", "");
        tmp.file("kept.txt", "");
        remove(&tmp.path().join("gone")).expect("removes");
        remove(&tmp.path().join("kept.txt")).expect("removes");
        assert!(names(tmp.path()).is_empty());
        assert!(remove(&tmp.path().join("gone")).is_err());
    }

    #[test]
    fn removing_a_junction_leaves_its_target_alone() {
        let tmp = TempDir::new("junction");
        tmp.file("real/precious.txt", "keep me");
        let link = tmp.path().join("link");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(tmp.path().join("real")).output();
        if !made.is_ok_and(|o| o.status.success()) {
            return; // Junctions are unavailable on this file system; nothing to check.
        }
        remove(&link).expect("removes the link");
        assert!(!link.exists());
        assert_eq!(fs::read_to_string(tmp.path().join("real/precious.txt")).expect("readable"), "keep me");
    }

    /// The heads of small pictures, written by hand.
    fn png_head(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    fn jpeg_head(width: u16, height: u16) -> Vec<u8> {
        // Start, a part of sixteen bytes to step over, then the part that tells the size.
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        bytes.extend([0u8; 14]);
        bytes.extend([0xFF, 0xFF, 0xC2, 0x00, 0x11, 0x08]);
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes
    }

    #[test]
    fn the_size_of_a_picture_is_read_from_the_head_of_its_file() {
        let tmp = TempDir::new("picture-size");
        let size_of = |name: &str, bytes: &[u8]| {
            fs::write(tmp.path().join(name), bytes).expect("written");
            picture_size(&tmp.path().join(name), &Entry { name: name.into(), ..Entry::default() })
        };
        assert_eq!(size_of("a.png", &png_head(640, 480)), Some((640, 480)));
        assert_eq!(size_of("b.gif", b"GIF89a\x40\x01\xf0\x00rest"), Some((320, 240)));
        assert_eq!(size_of("c.jpg", &jpeg_head(1920, 1080)), Some((1920, 1080)));
        let mut bmp = b"BM".to_vec();
        bmp.extend([0u8; 12]);
        bmp.extend(40u32.to_le_bytes());
        bmp.extend(100i32.to_le_bytes());
        bmp.extend((-50i32).to_le_bytes());
        assert_eq!(size_of("d.bmp", &bmp), Some((100, 50)), "rows from the top are a negative height");
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        webp.extend([0x1F, 0x03, 0x00, 0x57, 0x02, 0x00]);
        assert_eq!(size_of("e.webp", &webp), Some((800, 600)));
        assert_eq!(size_of("f.ico", &[0, 0, 1, 0, 1, 0, 0, 48, 0, 0]), Some((256, 48)));
    }

    #[test]
    fn what_is_not_a_picture_or_lies_about_itself_has_no_size() {
        let tmp = TempDir::new("picture-lies");
        let size_of = |name: &str, bytes: &[u8], attributes: u32| {
            fs::write(tmp.path().join(name), bytes).expect("written");
            picture_size(&tmp.path().join(name), &Entry { name: name.into(), attributes, ..Entry::default() })
        };
        assert_eq!(size_of("notes.txt", &png_head(10, 10), 0), None, "only pictures are opened");
        assert_eq!(size_of("cut.png", &png_head(10, 10)[..18], 0), None, "a head cut short");
        assert_eq!(size_of("empty.jpg", b"", 0), None);
        assert_eq!(size_of("text.jpg", b"not a picture at all, only called one", 0), None);
        assert_eq!(size_of("nothing.png", &png_head(0, 10), 0), None);
        assert_eq!(size_of("cloud.png", &png_head(10, 10), 0x0040_0000), None, "a file kept in the cloud is not fetched to be measured");
        // A JPEG whose parts lead nowhere, and one whose part claims to run past the end.
        assert_eq!(size_of("loop.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xD9], 0), None);
        assert_eq!(size_of("far.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 0xFF, 0xFF, 1, 2, 3], 0), None);
        assert_eq!(picture_size(&tmp.path().join("gone.png"), &Entry { name: "gone.png".into(), ..Entry::default() }), None);
    }

    #[test]
    fn a_folder_ordered_by_the_size_of_its_pictures_has_them_measured() {
        let tmp = TempDir::new("picture-order");
        fs::write(tmp.path().join("small.png"), png_head(16, 16)).expect("written");
        fs::write(tmp.path().join("large.png"), png_head(800, 600)).expect("written");
        fs::write(tmp.path().join("notes.txt"), "words").expect("written");
        let (entries, _) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Dimensions, true), false).expect("listable");
        let seen: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.pixels)).collect();
        assert_eq!(seen, [("large.png", (800, 600)), ("small.png", (16, 16)), ("notes.txt", (0, 0))]);
        let (plain, _) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Name, false), false).expect("listable");
        assert!(plain.iter().all(|e| e.pixels == (0, 0)), "no file is opened unless the order asks for it");
    }

    #[test]
    fn hidden_entries_are_listed_counted_and_found_only_when_asked_for_and_what_is_the_systems_never() {
        let tmp = TempDir::new("hidden-entries");
        tmp.file("plain.txt", "");
        let mark = |name: &str, flag: &str| {
            let path = tmp.file(name, "");
            assert!(std::process::Command::new("attrib").arg(flag).arg(&path).status().expect("attrib runs").success());
        };
        mark("hidden.txt", "+h");
        mark("system.txt", "+s");
        let named = |hidden: bool| -> Vec<String> {
            let (entries, _) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Name, false), hidden).expect("listable");
            entries.into_iter().map(|entry| entry.name).collect()
        };
        assert_eq!(named(false), ["plain.txt"]);
        assert_eq!(named(true), ["hidden.txt", "plain.txt"], "what Windows keeps for itself stays out of sight");
        assert_eq!((look(tmp.path(), false), look(tmp.path(), true)), (Found::Holds(1), Found::Holds(2)));
        let found = |hidden: bool| search(tmp.path(), "txt", hidden, &|| false).expect("not stopped").len();
        assert_eq!((found(false), found(true)), (1, 2));
        let (entries, _) = list(tmp.path(), LIST_LIMIT, Order::by(SortBy::Name, false), true).expect("listable");
        assert!(entries[0].is_hidden() && !entries[1].is_hidden(), "and the listing says which they are");
    }

    #[test]
    fn every_picture_asked_about_is_answered_and_nothing_outside_the_folder_is_read() {
        let tmp = TempDir::new("picture-sizes");
        let dir = tmp.path().join("pictures");
        fs::create_dir_all(dir.join("deeper")).expect("dirs");
        fs::write(dir.join("wide.png"), png_head(800, 600)).expect("written");
        fs::write(dir.join("deeper").join("tall.png"), png_head(300, 900)).expect("written");
        fs::write(dir.join("broken.png"), "not a picture").expect("written");
        fs::write(dir.join("huge.png"), png_head(4_000_000, 10)).expect("written");
        fs::write(tmp.path().join("outside.png"), png_head(7, 7)).expect("written");

        let ask = |names: &[&str]| -> Vec<(String, u32)> { names.iter().map(|name| ((*name).to_owned(), 0)).collect() };
        let names = ["wide.png", "deeper\\tall.png", "broken.png", "gone.png", "huge.png", "..\\outside.png", "notes.txt"];
        let answered = picture_sizes(&dir, ask(&names));
        let sizes: Vec<(u32, u32)> = answered.iter().map(|(_, size)| *size).collect();
        assert_eq!(answered.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), names, "each by its name, in the order asked");
        assert_eq!(sizes[..2], [(800, 600), (300, 900)], "what a search found lies deeper, and is read where it lies");
        assert_eq!(sizes[2..], [NO_SIZE; 5], "no size to tell, not there, not believed, not below the folder, not a picture");

        // A file kept in the cloud is not fetched to be measured.
        assert_eq!(picture_sizes(&dir, vec![("wide.png".into(), 0x0040_0000)]), [("wide.png".to_owned(), NO_SIZE)]);
    }

    #[test]
    fn no_more_sizes_are_read_in_one_go_than_a_batch_holds() {
        let tmp = TempDir::new("picture-batch");
        let wanted: Vec<(String, u32)> = (0..SIZES_AT_ONCE + 40).map(|n| (format!("{n}.png"), 0)).collect();
        assert_eq!(picture_sizes(tmp.path(), wanted).len(), SIZES_AT_ONCE);
    }
}
