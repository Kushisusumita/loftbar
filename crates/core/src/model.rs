//! What the panel shows: folders and the things inside them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::{FolderConfig, FolderOrder, Order, SortBy};
use crate::i18n::day_of;
use crate::icons::Icon;
use crate::names::split_ext;

/// Identity of a panel folder for the lifetime of the process. Positions change when
/// folders are reordered; ids do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(pub u32);

/// What a directory is known by on its drive, whatever it is called and wherever on that
/// drive it lies: the identity its file system gave it. A folder renamed or moved behind
/// our back is found again by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DirId {
    pub volume: u64,
    pub file: u128,
}

impl DirId {
    /// As it is written in the settings file.
    pub fn to_text(self) -> String {
        format!("{:016x}-{:032x}", self.volume, self.file)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (volume, file) = text.split_once('-')?;
        let whole = volume.len() == 16 && file.len() == 32 && text.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit());
        whole.then(|| Some(Self { volume: u64::from_str_radix(volume, 16).ok()?, file: u128::from_str_radix(file, 16).ok()? }))?
    }
}

/// The kinds of file a picture of the user's own may be.
pub const PICTURE_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "bmp", "gif", "ico", "webp"];
/// Files a picture can be taken out of: a program's own icon, or a shortcut's.
pub const ICON_SOURCES: [&str; 2] = ["exe", "lnk"];
/// The most pictures of their own a user keeps.
pub const MAX_PICTURES: usize = 120;

/// Whether `name` is what a picture is kept under: sixteen hex digits from the hash of
/// its contents, and its kind. Only such a name is ever joined onto the pictures folder.
pub fn is_picture_name(name: &str) -> bool {
    let hex = |hash: &str| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    name.split_once('.').is_some_and(|(hash, kind)| hex(hash) && PICTURE_EXTS.contains(&kind))
}

/// A directory the user put on the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: TabId,
    pub path: PathBuf,
    /// Display name. Renaming a folder on the panel changes this, never the directory.
    pub title: String,
    pub icon: Icon,
    /// The user picked the icon. Otherwise it follows the folder's name.
    pub own_icon: bool,
    /// A picture of the user's own, worn instead of the icon: the name it is kept under.
    pub picture: Option<String>,
    /// A search kept on the panel: the folder opens searched for these words, below its
    /// directory at any depth. None for a folder that opens as itself.
    pub query: Option<String>,
    /// Unpinned folders are remembered but not shown on the panel.
    pub pinned: bool,
    /// Number of entries, once the directory has been read.
    pub count: Option<usize>,
    /// The directory is not there: deleted, renamed behind our back, or on a drive that
    /// is not connected. The folder is remembered and comes back with its directory.
    pub missing: bool,
    /// The directory's identity, once it has been seen.
    pub dir_id: Option<DirId>,
}

pub const MAX_FOLDERS: usize = 64;
pub const MAX_TITLE_CHARS: usize = 64;

/// Builds the folder list from configuration, dropping what cannot be shown: relative
/// paths, repeats of a directory already listed, and anything past the limit. A search
/// kept of a directory is not a repeat of the directory, nor of another search of it.
pub fn folders_from_config(entries: &[FolderConfig]) -> Vec<Folder> {
    let mut seen = Vec::new();
    let mut folders = Vec::new();
    for entry in entries {
        let query = entry.query.as_deref().and_then(clean_title);
        let identity = format!("{}\n{}", entry.path.to_string_lossy().to_lowercase(), query.as_deref().unwrap_or_default().to_lowercase());
        if !entry.path.is_absolute() || seen.contains(&identity) || folders.len() == MAX_FOLDERS {
            continue;
        }
        seen.push(identity);
        let title = clean_title(&entry.title).unwrap_or_else(|| title_from_path(&entry.path));
        folders.push(Folder {
            id: TabId(folders.len() as u32),
            icon: entry.icon.unwrap_or_else(|| Icon::for_folder_name(&title)),
            own_icon: entry.icon.is_some(),
            picture: entry.picture.clone().filter(|name| is_picture_name(name)),
            query,
            path: entry.path.clone(),
            title,
            pinned: entry.pinned,
            count: None,
            missing: false,
            dir_id: entry.id.as_deref().and_then(DirId::parse),
        });
    }
    folders
}

pub fn folders_to_config(folders: &[Folder]) -> Vec<FolderConfig> {
    let entry = |f: &Folder| FolderConfig {
        path: f.path.clone(),
        title: f.title.clone(),
        icon: f.own_icon.then_some(f.icon),
        pinned: f.pinned,
        id: f.dir_id.map(DirId::to_text),
        picture: f.picture.clone(),
        query: f.query.clone(),
    };
    folders.iter().map(entry).collect()
}

/// A usable panel title, or `None` if nothing printable is left.
pub fn clean_title(raw: &str) -> Option<String> {
    let title: String = raw.trim().chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
    (!title.is_empty()).then_some(title)
}

/// The last component of the path, or the whole path for a drive root.
pub fn title_from_path(path: &Path) -> String {
    let whole = path.to_string_lossy();
    let name = path.file_name().map_or_else(|| whole.clone(), |n| n.to_string_lossy());
    clean_title(&name).or_else(|| clean_title(&whole)).unwrap_or_else(|| "?".to_owned())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EntryKind {
    Dir,
    #[default]
    File,
}

/// One thing inside a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The name on disk. An entry found by a search is named by its path below the
    /// folder that was searched, with backslashes between the parts.
    pub name: String,
    pub kind: EntryKind,
    /// Size in bytes; zero for a folder.
    pub size: u64,
    /// Seconds since 1970.
    pub modified: u64,
    pub created: u64,
    /// How many seconds the clock of this place was ahead of universal time when the
    /// entry was last changed: what turns `modified` into the time a person would read.
    pub zone: i32,
    /// The attribute bits Windows keeps for it.
    pub attributes: u32,
    /// What Windows calls its kind, such as "Text Document"; empty when not asked.
    pub type_name: Arc<str>,
    /// The width and height of a picture, when they were read; otherwise zeros.
    pub pixels: (u32, u32),
    /// How tall its tile stands in the wall of pictures, in thousandths of the tile's
    /// width: [`Entry::shape`], kept here while the folder is looked at that way so
    /// that thousands of tiles are laid by adding numbers. Zero when not worked out.
    pub wall: u16,
}

/// The kinds of picture whose width and height are written at the head of the file,
/// where they can be read without decoding anything.
pub const SIZED_PICTURES: [&str; 7] = [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".ico"];
/// What is put down as the size of a picture whose head was read and told none: it is
/// not asked again, and stands as a square.
pub const NO_SIZE: (u32, u32) = (1, 1);
/// How tall a tile of the wall may stand for its width, at the least and at the most:
/// a picture longer one way than this shows its middle.
const SHAPE_SPAN: (u64, u64) = (450, 2400);
/// The shape of a tile that shows an icon and a name, and of a video's, which is
/// wider than it is tall until a picture of it says otherwise.
pub const SHAPE_PLAIN: u16 = 780;
const SHAPE_VIDEO: u16 = 563;
const SHAPE_SQUARE: u16 = 1000;

/// The attributes File Explorer shows, in the order it writes their letters.
const ATTRIBUTE_LETTERS: [(u32, char); 9] =
    [(0x1, 'R'), (0x2, 'H'), (0x4, 'S'), (0x10, 'D'), (0x20, 'A'), (0x400, 'L'), (0x800, 'C'), (0x1000, 'O'), (0x4000, 'E')];

/// Attribute bits as the letters File Explorer shows for them: "RA", "D".
pub fn attribute_letters(attributes: u32) -> String {
    ATTRIBUTE_LETTERS.iter().filter(|(bit, _)| attributes & bit != 0).map(|(_, letter)| *letter).collect()
}

const SHORTCUT_EXTS: &[&str] = &[".lnk", ".url", ".appref-ms"];
const LAUNCH_EXTS: &[&str] = &[".lnk", ".url", ".appref-ms", ".exe", ".bat", ".cmd", ".msi"];
const IMAGE_EXTS: &[&str] = &[".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp", ".svg", ".fig", ".ico", ".heic"];
const AUDIO_EXTS: &[&str] = &[".mp3", ".wav", ".flac", ".ogg", ".m4a", ".m3u", ".aac"];
const VIDEO_EXTS: &[&str] = &[".mp4", ".mkv", ".avi", ".mov", ".webm", ".wmv"];
const CODE_EXTS: &[&str] = &[
    ".html", ".css", ".js", ".ts", ".py", ".ps1", ".json", ".rs", ".toml", ".xml", ".yml", ".yaml", ".c", ".cpp", ".h", ".cs", ".go", ".sh",
];
/// What is written in plain words besides code: the kinds whose beginning can be read
/// in a look at the file.
const TEXT_EXTS: &[&str] = &[".txt", ".md", ".log", ".ini", ".cfg", ".conf", ".csv", ".tsv", ".bat", ".cmd", ".srt", ".gitignore"];

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }

    /// The last part of the name: all of it, unless a search found the entry deeper down.
    pub fn leaf(&self) -> &str {
        self.name.rsplit('\\').next().unwrap_or(&self.name)
    }

    /// Where below the searched folder the entry lies; empty for one right inside it.
    pub fn below(&self) -> &str {
        self.name.rsplit_once('\\').map_or("", |(folders, _)| folders)
    }

    /// A picture of a kind that tells its width and height at the head of its file.
    pub fn tells_its_size(&self) -> bool {
        !self.is_dir() && is_one_of(split_ext(self.leaf()).1, &SIZED_PICTURES)
    }

    /// Such a picture whose head has not been read yet.
    pub fn awaits_its_size(&self) -> bool {
        self.pixels == (0, 0) && self.tells_its_size()
    }

    /// How tall the tile of this entry stands in the wall of pictures, in thousandths
    /// of its width. A picture keeps its own proportions, within what a tile may be;
    /// one whose size is not known yet holds a square.
    pub fn shape(&self) -> u16 {
        match self.pixels {
            (width, height) if width > 0 && height > 0 && !self.is_dir() => {
                (u64::from(height) * 1000 / u64::from(width)).clamp(SHAPE_SPAN.0, SHAPE_SPAN.1) as u16
            }
            _ if self.is_dir() => SHAPE_PLAIN,
            _ => {
                let ext = split_ext(self.leaf()).1;
                if is_one_of(ext, VIDEO_EXTS) {
                    SHAPE_VIDEO
                } else if is_one_of(ext, IMAGE_EXTS) {
                    SHAPE_SQUARE
                } else {
                    SHAPE_PLAIN
                }
            }
        }
    }

    /// Windows marks the entry as hidden.
    pub fn is_hidden(&self) -> bool {
        self.attributes & 0x2 != 0
    }

    /// The name as a folder window writes it. Without `extensions` a file is named by
    /// what stands before its last dot, as in File Explorer; a name that is nothing but
    /// an extension stays whole, and so does every folder's.
    pub fn shown(&self, extensions: bool) -> &str {
        let (stem, _) = split_ext(self.leaf());
        if extensions || self.is_dir() || stem.is_empty() { self.label() } else { stem }
    }

    /// The name as shown: shortcuts lose their extension, as they do in Explorer.
    pub fn label(&self) -> &str {
        let leaf = self.leaf();
        let (stem, ext) = split_ext(leaf);
        if !self.is_dir() && is_one_of(ext, SHORTCUT_EXTS) { stem } else { leaf }
    }

    /// A picture or a video: something that can show a small picture of itself.
    pub fn is_picture(&self) -> bool {
        let ext = split_ext(self.leaf()).1;
        !self.is_dir() && (is_one_of(ext, IMAGE_EXTS) || is_one_of(ext, VIDEO_EXTS))
    }

    /// A file of words: what it begins with can be read as text.
    pub fn is_text(&self) -> bool {
        let ext = split_ext(self.leaf()).1;
        !self.is_dir() && (is_one_of(ext, TEXT_EXTS) || is_one_of(ext, CODE_EXTS))
    }

    /// `folder_icon` is the icon of the panel folder the entry lives in: things you
    /// launch from a games or launchers folder wear that folder's glyph.
    pub fn icon(&self, folder_icon: Icon) -> Icon {
        if self.is_dir() {
            return Icon::Dir;
        }
        let ext = split_ext(&self.name).1;
        if is_one_of(ext, LAUNCH_EXTS) {
            if matches!(folder_icon, Icon::Pad | Icon::Play) { folder_icon } else { Icon::Play }
        } else if is_one_of(ext, IMAGE_EXTS) {
            Icon::Img
        } else if is_one_of(ext, AUDIO_EXTS) {
            Icon::Note
        } else if is_one_of(ext, VIDEO_EXTS) {
            Icon::Play
        } else if is_one_of(ext, CODE_EXTS) {
            Icon::Code
        } else {
            Icon::Doc
        }
    }
}

fn is_one_of(ext: &str, set: &[&str]) -> bool {
    set.iter().any(|known| known.eq_ignore_ascii_case(ext))
}

/// What entries of one group have in common. It says nothing in words: a window names
/// its groups in the language in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupKey {
    Folders,
    /// What is not a folder, where folders are the only group set apart.
    Files,
    /// Names that begin with a figure, with this letter, or with neither.
    Figures,
    Letter(char),
    Signs,
    /// Changed or made in this month of this year; or at a time nobody wrote down.
    Month(i64, u8),
    Undated,
    /// Of this kind, as Windows names it; or with these letters after the last dot.
    Kind(String),
    /// A step of size: [`SIZE_STEPS`] says where each begins.
    Size(u8),
    /// With these attributes, as letters.
    Attributes(String),
    /// A picture this wide and this high; zeros for what has no size to tell.
    Pixels(u32, u32),
}

/// Where the steps of size that files are grouped by begin, in bytes, past the first,
/// which is the empty file.
pub const SIZE_STEPS: [u64; 5] = [1, 16 << 10, 1 << 20, 128 << 20, 1 << 30];

impl GroupKey {
    /// What the groups are put in order by: folders ahead of everything, then each kind
    /// of group by what it is about.
    fn rank(&self) -> (u8, u64, String) {
        let plain = |rank: u8, number: u64| (rank, number, String::new());
        match self {
            GroupKey::Folders => plain(0, 0),
            GroupKey::Files => plain(1, 0),
            GroupKey::Figures => plain(2, 0),
            GroupKey::Letter(letter) => plain(2, 1 + u64::from(u32::from(*letter))),
            GroupKey::Signs => plain(2, u64::MAX),
            GroupKey::Month(year, month) => plain(3, (year * 12 + i64::from(*month)).max(0) as u64),
            GroupKey::Undated => plain(3, u64::MAX),
            GroupKey::Kind(name) => (4, 0, name.to_lowercase()),
            GroupKey::Size(step) => plain(5, u64::from(*step)),
            GroupKey::Attributes(letters) => (6, 0, letters.clone()),
            GroupKey::Pixels(0, _) | GroupKey::Pixels(_, 0) => plain(7, u64::MAX),
            GroupKey::Pixels(width, height) => {
                plain(7, u64::from(*width) * u64::from(*height) * 0x1_0000 + u64::from((*width).min(0xFFFF)))
            }
        }
    }
}

/// A run of entries that stand together under one name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub key: GroupKey,
    /// The place of its first entry among those on show, and how many it holds.
    pub first: usize,
    pub count: usize,
}

impl Entry {
    /// The group the entry stands in under `order`; none when nothing is grouped.
    pub fn group(&self, order: Order) -> Option<GroupKey> {
        if !order.grouped() {
            return None;
        }
        if self.is_dir() && order.folders_apart {
            return Some(GroupKey::Folders);
        }
        let Some(by) = order.group else { return Some(GroupKey::Files) };
        let month = |seconds: u64| match seconds {
            0 => GroupKey::Undated,
            seconds => {
                let (year, month, _) = day_of(seconds as i64 + i64::from(self.zone));
                GroupKey::Month(year, month as u8)
            }
        };
        let extension = || split_ext(self.leaf()).1.trim_start_matches('.').to_uppercase();
        Some(match by {
            SortBy::Name => match self.leaf().chars().next() {
                Some(first) if first.is_numeric() => GroupKey::Figures,
                Some(first) if first.is_alphabetic() => GroupKey::Letter(first.to_uppercase().next().unwrap_or(first)),
                _ => GroupKey::Signs,
            },
            SortBy::Modified => month(self.modified),
            SortBy::Created => month(self.created),
            SortBy::Attributes => GroupKey::Attributes(attribute_letters(self.attributes)),
            SortBy::Type if !self.type_name.is_empty() => GroupKey::Kind(self.type_name.to_string()),
            // A folder has no size, no extension and no width: folders stand together.
            _ if self.is_dir() => GroupKey::Folders,
            SortBy::Type | SortBy::Extension => GroupKey::Kind(extension()),
            SortBy::Size => GroupKey::Size(SIZE_STEPS.iter().filter(|begins| self.size >= **begins).count() as u8),
            SortBy::Dimensions if self.pixels == NO_SIZE => GroupKey::Pixels(0, 0),
            SortBy::Dimensions => GroupKey::Pixels(self.pixels.0, self.pixels.1),
        })
    }
}

/// The groups `entries` stand in, in the order `order` put them in: one for every run
/// of entries that belong together. None when nothing is grouped.
pub fn group_entries(entries: &[Entry], order: Order) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (at, key) in entries.iter().enumerate().filter_map(|(at, entry)| Some((at, entry.group(order)?))) {
        match groups.last_mut() {
            Some(last) if last.key == key => last.count += 1,
            _ => groups.push(Group { key, first: at, count: 1 }),
        }
    }
    groups
}

/// Orders entries the way a folder window shows them: by what `order` names, equal ones
/// by name, without regard to case. Folders stand where the order puts them: before
/// the files, or among them. An order that runs down is the same order turned round;
/// folders that are always first stay first, and they and the files are each turned
/// round on their own.
pub fn sort_entries(entries: &mut [Entry], order: Order) {
    let by = order.by;
    let apart = order.folders != FolderOrder::Mixed;
    // A key is worked out once for each entry, not at every comparison.
    entries.sort_by_cached_key(|e| {
        let leaf = e.leaf();
        let number = match by {
            SortBy::Modified => e.modified,
            SortBy::Created => e.created,
            SortBy::Size => e.size,
            // The larger picture is the one with more in it; of two as large, the wider.
            SortBy::Dimensions => u64::from(e.pixels.0) * u64::from(e.pixels.1) * 0x1_0000 + u64::from(e.pixels.0.min(0xFFFF)),
            SortBy::Name | SortBy::Type | SortBy::Extension | SortBy::Attributes => 0,
        };
        let extension = || split_ext(leaf).1.to_lowercase();
        let words = match by {
            // A kind that was not asked for falls back on the letters it would be told by.
            SortBy::Type if e.type_name.is_empty() => extension(),
            SortBy::Type => e.type_name.to_lowercase(),
            SortBy::Extension => extension(),
            SortBy::Attributes => attribute_letters(e.attributes),
            _ => String::new(),
        };
        (apart && !e.is_dir(), number, words, leaf.to_lowercase(), e.name.len())
    });
    match (order.descending, order.folders) {
        (false, _) => {}
        (true, FolderOrder::First) => {
            let (dirs, files) = entries.split_at_mut(entries.partition_point(Entry::is_dir));
            dirs.reverse();
            files.reverse();
        }
        (true, FolderOrder::Before | FolderOrder::Mixed) => entries.reverse(),
    }
    if order.grouped() {
        // The groups in their own order, each keeping inside it the order made above.
        entries.sort_by_cached_key(|entry| entry.group(order).map(|key| key.rank()));
        // Groups made by what the entries are ordered by run the way that order runs:
        // the newest month first when the newest file is first. Folders set apart
        // stay ahead.
        if order.descending && order.group == Some(order.by) {
            let ahead = entries.partition_point(|entry| entry.group(order) == Some(GroupKey::Folders));
            let rest = &mut entries[ahead..];
            rest.reverse();
            let mut begins = 0;
            for at in 1..=rest.len() {
                if at == rest.len() || rest[at - 1].group(order) != rest[at].group(order) {
                    rest[begins..at].reverse();
                    begins = at;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(path: &str, title: &str) -> FolderConfig {
        FolderConfig { path: path.into(), title: title.into(), icon: None, pinned: true, id: None, picture: None, query: None }
    }

    fn file(name: &str) -> Entry {
        Entry { name: name.into(), kind: EntryKind::File, ..Entry::default() }
    }

    fn dir(name: &str) -> Entry {
        Entry { name: name.into(), kind: EntryKind::Dir, ..Entry::default() }
    }

    #[test]
    fn folders_stand_before_the_files_first_whatever_the_order_or_among_them() {
        let item = |name: &str, kind, size| Entry { name: name.into(), kind, size, ..Entry::default() };
        let listed = || {
            vec![
                item("b.txt", EntryKind::File, 30),
                item("Яма", EntryKind::Dir, 0),
                item("a.txt", EntryKind::File, 10),
                item("Архив", EntryKind::Dir, 0),
            ]
        };
        let names = |folders, descending| {
            let mut entries = listed();
            sort_entries(&mut entries, Order { by: SortBy::Name, descending, folders, ..Order::default() });
            entries.into_iter().map(|e| e.name).collect::<Vec<_>>()
        };
        assert_eq!(names(FolderOrder::First, false), ["Архив", "Яма", "a.txt", "b.txt"]);
        assert_eq!(names(FolderOrder::First, true), ["Яма", "Архив", "b.txt", "a.txt"], "first still, each turned round");
        assert_eq!(names(FolderOrder::Before, false), ["Архив", "Яма", "a.txt", "b.txt"]);
        assert_eq!(names(FolderOrder::Before, true), ["b.txt", "a.txt", "Яма", "Архив"], "the whole order turned round");
        assert_eq!(names(FolderOrder::Mixed, false), ["a.txt", "b.txt", "Архив", "Яма"], "each where its name puts it");
        assert_eq!(names(FolderOrder::Mixed, true), ["Яма", "Архив", "b.txt", "a.txt"]);
    }

    /// The names of `entries` once put in `order`, a bar wherever a group ends.
    fn grouped(mut entries: Vec<Entry>, order: Order) -> String {
        sort_entries(&mut entries, order);
        let groups = group_entries(&entries, order);
        assert_eq!(groups.iter().map(|group| group.count).sum::<usize>(), entries.len(), "every entry is in a group");
        let run =
            |group: &Group| entries[group.first..group.first + group.count].iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
        groups.iter().map(run).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn entries_are_gathered_by_the_letter_their_names_begin_with() {
        let listed =
            || vec![file("банан"), file("Арбуз"), file("7z.exe"), file("абрикос"), file("_tmp"), file("apple"), dir("Архив"), file("42")];
        let by_name = Order { group: Some(SortBy::Name), ..Order::default() };
        assert_eq!(grouped(listed(), by_name), "42 7z.exe | apple | Архив абрикос Арбуз | банан | _tmp", "folders first inside a group");
        let keys: Vec<GroupKey> = {
            let mut entries = listed();
            sort_entries(&mut entries, by_name);
            group_entries(&entries, by_name).into_iter().map(|group| group.key).collect()
        };
        assert_eq!(keys, [GroupKey::Figures, GroupKey::Letter('A'), GroupKey::Letter('А'), GroupKey::Letter('Б'), GroupKey::Signs]);
        // Down the alphabet, the groups run down it too.
        let down = Order { descending: true, ..by_name };
        assert_eq!(grouped(listed(), down), "_tmp | банан | Архив Арбуз абрикос | apple | 7z.exe 42");
        // Folders set apart are a group of their own, ahead of the letters whichever way those run.
        let apart = Order { folders_apart: true, ..down };
        assert_eq!(grouped(listed(), apart), "Архив | _tmp | банан | Арбуз абрикос | apple | 7z.exe 42");
        assert_eq!(
            grouped(listed(), Order { folders_apart: true, ..Order::default() }),
            "Архив | 42 7z.exe _tmp apple абрикос Арбуз банан"
        );
        assert_eq!(group_entries(&listed(), Order::default()), [], "no groups unless they are asked for");
    }

    #[test]
    fn entries_are_gathered_by_month_by_kind_by_size_and_by_what_else_they_are_ordered_by() {
        let at = |name: &str, modified, size| Entry { modified, size, zone: 3 * 3600, ..file(name) };
        // 31 December 2025 22:30 universal time is the first of January where the clock is three hours ahead.
        let listed = || {
            vec![
                at("new.txt", 1_767_220_200, 5),
                at("old.log", 1_700_000_000, 20_000),
                at("none.bin", 0, 0),
                at("mid.txt", 1_767_300_000, 2 << 20),
            ]
        };
        let by = |group, by, descending| Order { group: Some(group), by, descending, ..Order::default() };
        assert_eq!(
            grouped(listed(), by(SortBy::Modified, SortBy::Name, false)),
            "old.log | mid.txt new.txt | none.bin",
            "oldest month first, what has no date last"
        );
        let months: Vec<GroupKey> = group_entries(&[listed()[0].clone(), listed()[1].clone()], by(SortBy::Modified, SortBy::Name, false))
            .into_iter()
            .map(|group| group.key)
            .collect();
        assert_eq!(months, [GroupKey::Month(2026, 1), GroupKey::Month(2023, 11)], "by the clock of the place");
        // Ordered by the same thing downwards, the newest month comes first; ordered by another, the months keep their order.
        assert_eq!(grouped(listed(), by(SortBy::Modified, SortBy::Modified, true)), "none.bin | mid.txt new.txt | old.log");
        assert_eq!(grouped(listed(), by(SortBy::Modified, SortBy::Size, true)), "old.log | mid.txt new.txt | none.bin");
        assert_eq!(grouped(listed(), by(SortBy::Extension, SortBy::Name, false)), "none.bin | old.log | mid.txt new.txt");
        assert_eq!(grouped(listed(), by(SortBy::Size, SortBy::Name, false)), "none.bin | new.txt | old.log | mid.txt");
        let mut with_folder = listed();
        with_folder.push(dir("Архив"));
        assert_eq!(
            grouped(with_folder, by(SortBy::Size, SortBy::Name, false)),
            "Архив | none.bin | new.txt | old.log | mid.txt",
            "a folder has no size"
        );
        let kinds = vec![
            Entry { type_name: "Text Document".into(), ..file("b.txt") },
            Entry { type_name: "Archive".into(), ..file("a.zip") },
            Entry { type_name: "Text Document".into(), ..file("a.txt") },
        ];
        assert_eq!(grouped(kinds, by(SortBy::Type, SortBy::Name, false)), "a.zip | a.txt b.txt");
        let sized = |name: &str, pixels| Entry { pixels, ..file(name) };
        let pictures = vec![
            sized("b.png", (64, 64)),
            sized("a.png", (64, 64)),
            sized("big.png", (640, 480)),
            sized("odd.png", NO_SIZE),
            file("t.txt"),
        ];
        assert_eq!(grouped(pictures, by(SortBy::Dimensions, SortBy::Name, false)), "a.png b.png | big.png | odd.png t.txt");
        assert!(by(SortBy::Dimensions, SortBy::Name, false).reads_files(), "the sizes are read for the groups as they are for the order");
    }

    #[test]
    fn entries_are_ordered_by_kind_by_attributes_and_by_how_large_a_picture_is() {
        let names = |entries: &[Entry]| entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let kind = |name: &str, kind: &str| Entry { type_name: kind.into(), ..file(name) };
        let mut entries = vec![kind("b.txt", "Text Document"), kind("a.zip", "Archive"), kind("c.md", "Markdown Source"), file("d.bin")];
        sort_entries(&mut entries, Order::by(SortBy::Type, false));
        assert_eq!(names(&entries), ["d.bin", "a.zip", "c.md", "b.txt"], "one without a kind is told by its letters");
        sort_entries(&mut entries, Order::by(SortBy::Extension, false));
        assert_eq!(names(&entries), ["d.bin", "c.md", "b.txt", "a.zip"]);

        let marked = |name: &str, attributes| Entry { attributes, ..file(name) };
        let mut entries = vec![marked("read-only.txt", 0x21), marked("plain.txt", 0x20), marked("bare.txt", 0)];
        sort_entries(&mut entries, Order::by(SortBy::Attributes, false));
        assert_eq!(names(&entries), ["bare.txt", "plain.txt", "read-only.txt"]);
        assert_eq!((attribute_letters(0x21), attribute_letters(0x10), attribute_letters(0x23)), ("RA".into(), "D".into(), "RHA".into()));

        let sized = |name: &str, pixels| Entry { pixels, ..file(name) };
        let mut entries =
            vec![sized("wide.png", (200, 100)), sized("tall.png", (100, 200)), sized("small.png", (16, 16)), file("notes.txt")];
        sort_entries(&mut entries, Order::by(SortBy::Dimensions, true));
        assert_eq!(names(&entries), ["wide.png", "tall.png", "small.png", "notes.txt"]);
    }

    #[test]
    fn a_search_kept_of_a_directory_is_listed_beside_the_directory_itself() {
        let kept = |query: &str| FolderConfig { query: Some(query.into()), ..cfg("D:\\Work", "отчёты") };
        let folders = folders_from_config(&[
            cfg("D:\\Work", "Работа"),
            kept("отчёт"),
            kept("Отчёт"),
            kept("смета"),
            kept(" \t"),
            cfg("d:\\work", "again"),
        ]);
        let listed: Vec<_> = folders.iter().map(|f| f.query.as_deref()).collect();
        assert_eq!(listed, [None, Some("отчёт"), Some("смета")], "a repeat of a search is dropped, and one of no words is the directory");
        assert_eq!(folders_from_config(&folders_to_config(&folders)), folders, "and comes back from the settings as it went");
    }

    #[test]
    fn relative_paths_and_repeats_are_dropped() {
        let folders = folders_from_config(&[
            cfg("C:\\Games", "Игры"),
            cfg("games", "relative"),
            cfg("c:\\games", "same directory, other case"),
            cfg("D:\\Work", ""),
        ]);
        let titles: Vec<_> = folders.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles, ["Игры", "Work"]);
        assert_eq!(folders[0].icon, Icon::Pad);
        assert_eq!(folders[1].id, TabId(1));
    }

    #[test]
    fn an_icon_is_written_down_only_when_it_was_chosen() {
        let chosen = FolderConfig { icon: Some(Icon::Star), ..cfg("D:\\Work", "Работа") };
        let folders = folders_from_config(&[cfg("C:\\Games", "Игры"), chosen]);
        assert_eq!((folders[0].icon, folders[0].own_icon), (Icon::Pad, false), "suggested by the name");
        assert_eq!((folders[1].icon, folders[1].own_icon), (Icon::Star, true));
        let written: Vec<_> = folders_to_config(&folders).into_iter().map(|f| f.icon).collect();
        assert_eq!(written, [None, Some(Icon::Star)]);
    }

    #[test]
    fn the_folder_list_is_capped() {
        let many: Vec<_> = (0..MAX_FOLDERS + 10).map(|n| cfg(&format!("C:\\f{n}"), "")).collect();
        assert_eq!(folders_from_config(&many).len(), MAX_FOLDERS);
    }

    #[test]
    fn titles_are_trimmed_stripped_of_control_characters_and_capped() {
        assert_eq!(clean_title("  Игры\u{7}\n "), Some("Игры".into()));
        assert_eq!(clean_title(" \t "), None);
        assert_eq!(clean_title(&"я".repeat(200)).map(|t| t.chars().count()), Some(MAX_TITLE_CHARS));
    }

    #[test]
    fn a_drive_root_is_titled_by_its_path() {
        assert_eq!(title_from_path(Path::new("D:\\")), "D:\\");
        assert_eq!(title_from_path(Path::new("D:\\Музыка")), "Музыка");
    }

    #[test]
    fn folders_survive_a_round_trip_through_configuration() {
        let folders = folders_from_config(&[cfg("C:\\Games", "Игры"), cfg("D:\\Work", "Работа")]);
        assert_eq!(folders_from_config(&folders_to_config(&folders)), folders);
    }

    #[test]
    fn shortcuts_are_shown_without_their_extension() {
        assert_eq!(file("Steam.lnk").label(), "Steam");
        assert_eq!(file("Сайт.URL").label(), "Сайт");
        assert_eq!(file("Отчёт.docx").label(), "Отчёт.docx");
        assert_eq!(Entry { name: "Архив.lnk".into(), kind: EntryKind::Dir, ..Entry::default() }.label(), "Архив.lnk");
    }

    #[test]
    fn icons_follow_the_kind_of_file() {
        assert_eq!(file("Кот.JPG").icon(Icon::Dir), Icon::Img);
        assert_eq!(file("Демо.wav").icon(Icon::Dir), Icon::Note);
        assert_eq!(file("Обзор.mp4").icon(Icon::Dir), Icon::Play);
        assert_eq!(file("bot.py").icon(Icon::Dir), Icon::Code);
        assert_eq!(file("Договор.pdf").icon(Icon::Dir), Icon::Doc);
        assert_eq!(file("README").icon(Icon::Dir), Icon::Doc);
        assert_eq!(Entry { name: "Фото".into(), kind: EntryKind::Dir, ..Entry::default() }.icon(Icon::Pad), Icon::Dir);
    }

    #[test]
    fn launchable_things_wear_the_glyph_of_a_games_or_launchers_folder() {
        assert_eq!(file("Сапёр.lnk").icon(Icon::Pad), Icon::Pad);
        assert_eq!(file("Steam.exe").icon(Icon::Play), Icon::Play);
        assert_eq!(file("setup.exe").icon(Icon::Down), Icon::Play);
    }

    #[test]
    fn entries_can_be_ordered_by_date_size_or_kind_with_folders_always_first() {
        let item = |name: &str, kind, size, modified| Entry {
            name: name.into(),
            kind,
            size,
            modified,
            created: 100 - modified,
            ..Entry::default()
        };
        let mut entries = vec![
            item("b.txt", EntryKind::File, 30, 3),
            item("a.png", EntryKind::File, 10, 1),
            item("Zed", EntryKind::Dir, 0, 2),
            item("c.txt", EntryKind::File, 20, 2),
        ];
        let names = |entries: &[Entry]| entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        sort_entries(&mut entries, Order::by(SortBy::Size, false));
        assert_eq!(names(&entries), ["Zed", "a.png", "c.txt", "b.txt"]);
        sort_entries(&mut entries, Order::by(SortBy::Size, true));
        assert_eq!(names(&entries), ["Zed", "b.txt", "c.txt", "a.png"], "largest first, the folder still on top");
        sort_entries(&mut entries, Order::by(SortBy::Modified, true));
        assert_eq!(names(&entries), ["Zed", "b.txt", "c.txt", "a.png"]);
        sort_entries(&mut entries, Order::by(SortBy::Created, true));
        assert_eq!(names(&entries), ["Zed", "a.png", "c.txt", "b.txt"]);
        sort_entries(&mut entries, Order::by(SortBy::Extension, false));
        assert_eq!(names(&entries), ["Zed", "a.png", "b.txt", "c.txt"], "by extension, then by name");
    }

    #[test]
    fn an_entry_found_deeper_down_is_shown_by_its_own_name() {
        let found = Entry { name: "2024\\Отпуск\\Море.JPG".into(), ..Entry::default() };
        assert_eq!((found.leaf(), found.label(), found.icon(Icon::Dir)), ("Море.JPG", "Море.JPG", Icon::Img));
        assert_eq!((found.below(), Entry { name: "a.txt".into(), ..Entry::default() }.below()), ("2024\\Отпуск", ""));
        assert!(found.is_picture());
        assert!(!Entry { name: "notes.txt".into(), ..Entry::default() }.is_picture());
        assert!(!Entry { name: "Фото.png".into(), kind: EntryKind::Dir, ..Entry::default() }.is_picture(), "a folder is not a picture");
    }

    #[test]
    fn a_directorys_identity_is_written_down_and_read_back_and_nothing_else_is_taken_for_one() {
        let id = DirId { volume: 0x1234_5678_9abc_def0, file: 0x0003_0000_0000_5a1f };
        assert_eq!(id.to_text(), "123456789abcdef0-00000000000000000003000000005a1f");
        assert_eq!(DirId::parse(&id.to_text()), Some(id));
        for odd in [
            "",
            "123-456",
            "123456789abcdef0",
            "123456789abcdef0-0000000000000000000300000000zzzz",
            "+23456789abcdef0-00000000000000000003000000005a1f",
        ] {
            assert_eq!(DirId::parse(odd), None, "{odd:?}");
        }
        let kept = folders_from_config(&[FolderConfig { id: Some(id.to_text()), ..cfg("D:\\Work", "Работа") }]);
        assert_eq!(kept[0].dir_id, Some(id));
        assert_eq!(folders_to_config(&kept)[0].id, Some(id.to_text()));
    }

    #[test]
    fn only_a_name_made_from_a_hash_and_a_kind_of_picture_is_a_pictures_name() {
        assert!(is_picture_name("0123456789abcdef.png") && is_picture_name("ffffffffffffffff.webp"));
        for odd in [
            "",
            "cat.png",
            "0123456789abcdef",
            "0123456789ABCDEF.png",
            "0123456789abcdef.exe",
            "..\\0123456789abcdef.png",
            "0123456789abcdef.png.png",
        ] {
            assert!(!is_picture_name(odd), "{odd:?}");
        }
        let worn = FolderConfig { picture: Some("0123456789abcdef.png".into()), ..cfg("D:\\Work", "Работа") };
        let odd = FolderConfig { picture: Some("..\\secret.png".into()), ..cfg("D:\\Play", "Игры") };
        let kept = folders_from_config(&[worn, odd]);
        assert_eq!((kept[0].picture.as_deref(), kept[1].picture.as_deref()), (Some("0123456789abcdef.png"), None));
        assert_eq!(folders_to_config(&kept)[0].picture.as_deref(), Some("0123456789abcdef.png"));
    }

    #[test]
    fn folders_sort_before_files_and_case_is_ignored() {
        let mut entries = vec![
            file("яблоко.txt"),
            Entry { name: "Яма".into(), kind: EntryKind::Dir, ..Entry::default() },
            file("Арбуз.txt"),
            Entry { name: "архив".into(), kind: EntryKind::Dir, ..Entry::default() },
        ];
        sort_entries(&mut entries, Order::by(SortBy::Name, false));
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["архив", "Яма", "Арбуз.txt", "яблоко.txt"]);
    }
}
