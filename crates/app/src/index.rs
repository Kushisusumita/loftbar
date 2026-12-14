//! The names below a folder, kept ready for searching.
//!
//! Walking a tree of folders for every letter typed is what makes a search slow. Here
//! the names are read once, on several threads, into a list that is searched in memory:
//! a query over hundreds of thousands of names is answered at once. The list is kept
//! from one search to the next, and kept true by the file system itself: an NTFS
//! volume writes down every change, and tells any program in which directories names
//! changed, so only those are read again. Where a volume keeps no such journal, a list
//! is trusted for a moment and then read anew.
//!
//! Only names are kept: nothing is opened, and what the user's own account could not
//! list is not in the list. What a search finds is asked about on disk, each entry by
//! itself, when it is handed over, so sizes and dates are those of that moment.

use std::collections::HashMap;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use loftbar_core::model::Entry;
use loftbar_platform::{Journal, file_id};

use crate::files::{FOUND_LIMIT, SEARCH_DEPTH, SEARCH_SCAN_LIMIT, entry_of, is_real_dir, is_shown};

/// How many threads read directories at once. A disk answers several readers faster
/// than one, and more than a few gain nothing.
const READERS: usize = 4;
/// Fewer directories than this are read by the thread that asked: starting others
/// would take longer than the reading.
const WORTH_SHARING: usize = 16;
/// How long a list is trusted on a volume that keeps no journal of its changes.
const FRESH: Duration = Duration::from_secs(15);
/// The lists kept ready at once, and the names they may hold together: the list used
/// longest ago goes first.
const KEPT_TREES: usize = 3;
const KEPT_NAMES: usize = 800_000;

/// One directory of a tree: where it lies, and the names in it.
struct Dir {
    /// Its path below the root, with backslashes; empty for the root itself.
    rel: String,
    /// What the volume knows it by, where the volume keeps a journal.
    id: Option<u128>,
    depth: usize,
    /// The names in it, one to a line, and the same in small letters, line for line.
    names: String,
    lower: String,
    count: usize,
    /// The directories in it that are walked into, by their places in the tree.
    subdirs: Vec<usize>,
    /// Still there. One that is gone keeps its place, so that the others keep theirs.
    alive: bool,
}

/// What one reading of a directory found.
struct Read {
    names: String,
    lower: String,
    count: usize,
    /// The names of the directories to walk into.
    real_dirs: Vec<String>,
}

/// Reads the names in `path`. `None` when it cannot be read.
fn read(path: &Path, hidden: bool) -> Option<Read> {
    let mut found = Read { names: String::new(), lower: String::new(), count: 0, real_dirs: Vec::new() };
    for item in fs::read_dir(path).ok()?.flatten() {
        let Ok(meta) = item.metadata() else { continue };
        let Ok(name) = item.file_name().into_string() else { continue };
        // A name is one line of the list; none on Windows holds a line break.
        if !is_shown(meta.file_attributes(), hidden) || name.contains('\n') {
            continue;
        }
        if found.count > 0 {
            found.names.push('\n');
            found.lower.push('\n');
        }
        found.lower.push_str(&name.to_lowercase());
        found.names.push_str(&name);
        found.count += 1;
        if is_real_dir(&meta) {
            found.real_dirs.push(name);
        }
    }
    Some(found)
}

/// The names below one folder.
pub struct Tree {
    root: PathBuf,
    hidden: bool,
    dirs: Vec<Dir>,
    by_id: HashMap<u128, usize>,
    /// How many names the directories that are still there hold together.
    names: usize,
    gone: usize,
    /// The tree was larger than a list may be: what lies furthest down is not in it.
    cut: bool,
    /// The journal of the volume, and how far it has been read.
    journal: Option<(Journal, i64)>,
    read_at: Instant,
    used: u64,
}

impl Tree {
    /// Reads the names below `root`, level by level, so that what lies nearest is read
    /// first. `None` when `stop` said to give it up.
    pub fn build(root: &Path, hidden: bool, stop: &dyn Fn() -> bool) -> Option<Self> {
        // The journal is asked where it stands before anything is read: whatever
        // changes while the tree is being read is then told of afterwards.
        let journal = Journal::of(root);
        let top = Dir {
            rel: String::new(),
            id: None,
            depth: 0,
            names: String::new(),
            lower: String::new(),
            count: 0,
            subdirs: Vec::new(),
            alive: true,
        };
        let mut tree = Self {
            root: root.to_owned(),
            hidden,
            dirs: vec![top],
            by_id: HashMap::new(),
            names: 0,
            gone: 0,
            cut: false,
            journal,
            read_at: Instant::now(),
            used: 0,
        };
        tree.walk(vec![0], stop).then_some(tree)
    }

    /// Reads the directories at `level` and everything below them. Returns whether it
    /// got to the end without being told to stop.
    fn walk(&mut self, mut level: Vec<usize>, stop: &dyn Fn() -> bool) -> bool {
        while !level.is_empty() {
            if stop() {
                return false;
            }
            let mut deeper = Vec::new();
            for (at, found, id) in self.read_all(&level) {
                let Some(found) = found else { continue };
                let (rel, depth) = (self.dirs[at].rel.clone(), self.dirs[at].depth);
                self.names += found.count;
                if let Some(id) = id {
                    self.by_id.insert(id, at);
                }
                // Past what a list may hold, and below the last level, nothing is walked into.
                self.cut |= self.names >= SEARCH_SCAN_LIMIT;
                let walked = if self.cut || depth >= SEARCH_DEPTH { Vec::new() } else { found.real_dirs };
                for name in walked {
                    let below = if rel.is_empty() { name } else { format!("{rel}\\{name}") };
                    let child = Dir {
                        rel: below,
                        id: None,
                        depth: depth + 1,
                        names: String::new(),
                        lower: String::new(),
                        count: 0,
                        subdirs: Vec::new(),
                        alive: true,
                    };
                    self.dirs.push(child);
                    let place = self.dirs.len() - 1;
                    self.dirs[at].subdirs.push(place);
                    deeper.push(place);
                }
                let dir = &mut self.dirs[at];
                (dir.names, dir.lower, dir.count, dir.id) = (found.names, found.lower, found.count, id);
            }
            level = deeper;
        }
        true
    }

    /// Reads the directories at these places, on several threads when there are many.
    /// With each comes what the volume knows it by, where that is of use.
    fn read_all(&self, level: &[usize]) -> Vec<(usize, Option<Read>, Option<u128>)> {
        // Only what the readers need goes to them: the places and the root.
        let (hidden, ids, root, dirs) = (self.hidden, self.journal.is_some(), &self.root, &self.dirs);
        let one = |at: &usize| {
            let path = if dirs[*at].rel.is_empty() { root.clone() } else { root.join(&dirs[*at].rel) };
            let found = read(&path, hidden);
            let id = found.as_ref().filter(|_| ids).and_then(|_| file_id(&path));
            (*at, found, id)
        };
        if level.len() < WORTH_SHARING {
            return level.iter().map(one).collect();
        }
        let share = level.len().div_ceil(READERS);
        std::thread::scope(|scope| {
            let readers: Vec<_> = level.chunks(share).map(|part| scope.spawn(move || part.iter().map(one).collect::<Vec<_>>())).collect();
            // A reader that fell over read nothing: its directories count as unreadable.
            readers.into_iter().flat_map(|reader| reader.join().unwrap_or_default()).collect()
        })
    }

    /// Whether the list covers `dir` whole: the directory lies in it, and nothing below
    /// was left out.
    fn covers(&self, dir: &Path, hidden: bool) -> Option<String> {
        let below = dir.strip_prefix(&self.root).ok()?;
        let rel = below.to_str()?.trim_end_matches('\\').to_owned();
        let known = rel.is_empty() || self.dirs.iter().any(|d| d.alive && d.rel == rel);
        (self.hidden == hidden && !self.cut && known).then_some(rel)
    }

    /// Brings the list up to what is on disk now. Returns whether it can be trusted;
    /// if not, it has to be read anew.
    pub fn catch_up(&mut self) -> bool {
        let Some((journal, from)) = &self.journal else { return self.read_at.elapsed() < FRESH };
        let Ok((changed, now)) = journal.changed_since(*from) else { return false };
        let touched: Vec<usize> = changed.iter().filter_map(|id| self.by_id.get(id).copied()).filter(|at| self.dirs[*at].alive).collect();
        if let Some((_, from)) = &mut self.journal {
            *from = now;
        }
        for at in touched {
            if self.dirs[at].alive {
                self.read_again(at);
            }
        }
        // A list that is mostly holes, or has outgrown what a list may hold, is read anew.
        self.gone * 2 < self.dirs.len().max(8) && self.names < SEARCH_SCAN_LIMIT + SEARCH_SCAN_LIMIT / 4
    }

    /// Something changed in the directory at `at`: its names are read again, the
    /// directories that left it are let go with all below them, and new ones are read.
    fn read_again(&mut self, at: usize) {
        let path = if self.dirs[at].rel.is_empty() { self.root.clone() } else { self.root.join(&self.dirs[at].rel) };
        let Some(found) = read(&path, self.hidden) else { return self.let_go(at) };
        let (rel, depth) = (self.dirs[at].rel.clone(), self.dirs[at].depth);
        let leaf = |dirs: &[Dir], child: usize| dirs[child].rel.rsplit('\\').next().unwrap_or_default().to_owned();
        let before = std::mem::take(&mut self.dirs[at].subdirs);
        let mut kept = Vec::new();
        for child in before {
            if found.real_dirs.contains(&leaf(&self.dirs, child)) { kept.push(child) } else { self.let_go(child) }
        }
        let mut fresh = Vec::new();
        if depth < SEARCH_DEPTH {
            for name in &found.real_dirs {
                if !kept.iter().any(|child| &leaf(&self.dirs, *child) == name) {
                    let below = if rel.is_empty() { name.clone() } else { format!("{rel}\\{name}") };
                    self.dirs.push(Dir {
                        rel: below,
                        id: None,
                        depth: depth + 1,
                        names: String::new(),
                        lower: String::new(),
                        count: 0,
                        subdirs: Vec::new(),
                        alive: true,
                    });
                    fresh.push(self.dirs.len() - 1);
                }
            }
        }
        self.names = self.names + found.count - self.dirs[at].count;
        let dir = &mut self.dirs[at];
        (dir.names, dir.lower, dir.count) = (found.names, found.lower, found.count);
        dir.subdirs = kept.iter().chain(&fresh).copied().collect();
        self.walk(fresh, &|| false);
    }

    /// The directory at `at` is gone, and with it everything below it.
    fn let_go(&mut self, at: usize) {
        let mut going = vec![at];
        while let Some(at) = going.pop() {
            let dir = &mut self.dirs[at];
            if !std::mem::replace(&mut dir.alive, false) {
                continue;
            }
            going.extend(std::mem::take(&mut dir.subdirs));
            self.names -= std::mem::take(&mut dir.count);
            (dir.names, dir.lower) = (String::new(), String::new());
            if let Some(id) = dir.id.take() {
                self.by_id.remove(&id);
            }
            self.gone += 1;
        }
    }

    /// The paths, below the directory `below` of the tree, of the entries whose names
    /// hold every word of `query`, whatever the case: the nearest first, no more than a
    /// search hands back.
    fn find(&self, below: &str, query: &str) -> Vec<String> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut found = Vec::new();
        if words.is_empty() {
            return found;
        }
        for dir in self.dirs.iter().filter(|dir| dir.alive && dir.count > 0) {
            // The part of the directory's path that lies below where the search began.
            let inside = match below {
                "" => Some(dir.rel.as_str()),
                _ if dir.rel == below => Some(""),
                _ => dir.rel.strip_prefix(below).and_then(|rest| rest.strip_prefix('\\')),
            };
            let Some(inside) = inside else { continue };
            for (name, lower) in dir.names.split('\n').zip(dir.lower.split('\n')) {
                if words.iter().all(|word| lower.contains(word)) {
                    found.push(if inside.is_empty() { name.to_owned() } else { format!("{inside}\\{name}") });
                    if found.len() == FOUND_LIMIT {
                        return found;
                    }
                }
            }
        }
        found
    }

    /// What a search for `query` below the directory `below` hands back: every entry
    /// found, as the disk has it now. One that has gone since the list was read, or is
    /// no longer shown, is left out.
    pub fn entries(&self, below: &str, query: &str) -> Vec<Entry> {
        let from = if below.is_empty() { self.root.clone() } else { self.root.join(below) };
        let seen = |path: String| {
            let meta = fs::symlink_metadata(from.join(&path)).ok()?;
            is_shown(meta.file_attributes(), self.hidden).then(|| entry_of(path, &meta))
        };
        self.find(below, query).into_iter().filter_map(seen).collect()
    }
}

/// The lists kept ready from one search to the next.
#[derive(Default)]
pub struct Kept {
    trees: Vec<Tree>,
    clock: u64,
}

impl Kept {
    /// What a search for `query` below `dir` finds. `None` when `stop` says, once the
    /// names are ready, that nobody waits for the answer any more. The reading of a
    /// list is not given up for that: the next search needs it all the same.
    pub fn search(&mut self, dir: &Path, query: &str, hidden: bool, stop: &dyn Fn() -> bool) -> Option<Vec<Entry>> {
        let (at, below) = self.ready(dir, hidden)?;
        if stop() {
            return None;
        }
        Some(self.trees[at].entries(&below, query))
    }

    /// Gets the names below `dir` ready before anything is asked: a search is about to
    /// be typed.
    pub fn prepare(&mut self, dir: &Path, hidden: bool) {
        let _ = self.ready(dir, hidden);
    }

    /// Lets every list go: nobody has searched for a while.
    pub fn clear(&mut self) {
        self.trees.clear();
    }

    /// A list that covers `dir`, true to the disk, and where in it `dir` lies.
    fn ready(&mut self, dir: &Path, hidden: bool) -> Option<(usize, String)> {
        self.clock += 1;
        if let Some((at, below)) = self.trees.iter().enumerate().find_map(|(at, tree)| Some((at, tree.covers(dir, hidden)?))) {
            if self.trees[at].catch_up() {
                self.trees[at].used = self.clock;
                return Some((at, below));
            }
            self.trees.remove(at);
        }
        let mut tree = Tree::build(dir, hidden, &|| false)?;
        tree.used = self.clock;
        self.trees.push(tree);
        // The list used longest ago goes first; the one just read stays.
        while self.trees.len() > KEPT_TREES || self.trees.iter().map(|tree| tree.names).sum::<usize>() > KEPT_NAMES {
            let Some(oldest) = self.trees.iter().enumerate().filter(|(_, tree)| tree.used != self.clock).min_by_key(|(_, tree)| tree.used)
            else {
                break;
            };
            self.trees.remove(oldest.0);
        }
        Some((self.trees.len() - 1, String::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::TempDir;

    fn found(kept: &mut Kept, dir: &Path, query: &str) -> Vec<String> {
        let mut names: Vec<String> =
            kept.search(dir, query, false, &|| false).expect("an answer").into_iter().map(|entry| entry.name).collect();
        names.sort();
        names
    }

    /// The tests of what the journal brings need a volume that keeps one.
    fn journalled(dir: &Path) -> bool {
        Journal::of(dir).is_some()
    }

    #[test]
    fn what_is_made_after_the_names_were_read_is_found_without_reading_the_tree_again() {
        let tmp = TempDir::new("index-made");
        tmp.file("docs/old report.txt", "");
        tmp.file("docs/deep/older report.txt", "");
        if !journalled(tmp.path()) {
            return;
        }
        let mut kept = Kept::default();
        assert_eq!(found(&mut kept, tmp.path(), "report"), ["docs\\deep\\older report.txt", "docs\\old report.txt"]);
        let read_first = kept.trees[0].read_at;

        tmp.file("docs/new report.txt", "");
        assert_eq!(found(&mut kept, tmp.path(), "report").len(), 3, "the journal told where to look");
        assert_eq!(kept.trees.len(), 1);
        assert_eq!(kept.trees[0].read_at, read_first, "the same list, brought up to date: nothing was read anew");
    }

    #[test]
    fn a_folder_that_comes_goes_or_changes_its_name_is_followed_with_all_that_is_in_it() {
        let tmp = TempDir::new("index-folders");
        tmp.file("a/note one.txt", "");
        tmp.file("a/inner/note two.txt", "");
        if !journalled(tmp.path()) {
            return;
        }
        let mut kept = Kept::default();
        assert_eq!(found(&mut kept, tmp.path(), "note").len(), 2);

        // A folder made later, with a folder in it: both are read.
        tmp.file("b/fresh/note three.txt", "");
        assert_eq!(found(&mut kept, tmp.path(), "note three"), ["b\\fresh\\note three.txt"]);

        std::fs::rename(tmp.path().join("a"), tmp.path().join("renamed")).expect("renamed");
        let after = found(&mut kept, tmp.path(), "note");
        assert_eq!(
            after,
            ["b\\fresh\\note three.txt", "renamed\\inner\\note two.txt", "renamed\\note one.txt"],
            "under its new name, and no longer under the old"
        );

        std::fs::remove_dir_all(tmp.path().join("renamed")).expect("removed");
        assert_eq!(found(&mut kept, tmp.path(), "note"), ["b\\fresh\\note three.txt"], "what is gone is not found");
    }

    #[test]
    fn a_search_in_a_folder_below_uses_the_names_already_read_for_the_one_above() {
        let tmp = TempDir::new("index-below");
        tmp.file("top.txt", "");
        tmp.file("sub/in sub.txt", "");
        tmp.file("sub/deeper/in deeper.txt", "");
        tmp.file("subway/elsewhere.txt", "");
        let mut kept = Kept::default();
        assert_eq!(found(&mut kept, tmp.path(), "txt").len(), 4);
        assert_eq!(
            found(&mut kept, &tmp.path().join("sub"), "txt"),
            ["deeper\\in deeper.txt", "in sub.txt"],
            "named from where the search began"
        );
        assert_eq!(kept.trees.len(), 1, "one list serves both");
    }

    #[test]
    fn a_wide_level_is_read_by_several_readers_and_nothing_is_lost() {
        let tmp = TempDir::new("index-wide");
        for n in 0..3 * WORTH_SHARING {
            tmp.file(&format!("dir {n:02}/leaf {n:02}.txt"), "");
        }
        let tree = Tree::build(tmp.path(), false, &|| false).expect("not stopped");
        assert_eq!(tree.find("", "leaf").len(), 3 * WORTH_SHARING);
        assert_eq!(tree.find("", "leaf 07"), ["dir 07\\leaf 07.txt"]);
        assert_eq!(tree.names, 6 * WORTH_SHARING, "every folder and every file is a name");
    }

    #[test]
    fn hidden_names_are_a_list_of_their_own() {
        let tmp = TempDir::new("index-hidden");
        tmp.file("seen.txt", "");
        let hidden = tmp.file("unseen.txt", "");
        assert!(std::process::Command::new("attrib").arg("+h").arg(&hidden).status().expect("attrib runs").success());
        let mut kept = Kept::default();
        let count = |kept: &mut Kept, hidden: bool| kept.search(tmp.path(), "seen", hidden, &|| false).expect("an answer").len();
        assert_eq!((count(&mut kept, false), count(&mut kept, true)), (1, 2));
        assert_eq!(kept.trees.len(), 2, "what was read without the hidden entries does not answer for them");
    }

    #[test]
    fn only_a_few_lists_are_kept_and_the_one_used_longest_ago_goes_first() {
        let tmp = TempDir::new("index-kept");
        let mut kept = Kept::default();
        for n in 0..KEPT_TREES + 2 {
            tmp.file(&format!("root {n}/file.txt"), "");
            kept.prepare(&tmp.path().join(format!("root {n}")), false);
        }
        assert_eq!(kept.trees.len(), KEPT_TREES);
        assert!(kept.trees.iter().all(|tree| !tree.root.ends_with("root 0")), "the first one read was let go");
        kept.clear();
        assert!(kept.trees.is_empty());
    }

    #[test]
    fn an_answer_nobody_waits_for_is_not_made_but_the_names_stay_ready() {
        let tmp = TempDir::new("index-stop");
        tmp.file("a.txt", "");
        let mut kept = Kept::default();
        assert!(kept.search(tmp.path(), "a", false, &|| true).is_none());
        assert_eq!(kept.trees.len(), 1, "the next letter finds them read");
    }
}
