//! The change journal of an NTFS volume, read the way any program may read it.
//!
//! The file system writes down every change it makes. A program without special rights
//! may not read the table of all files, and is not told the names in the journal; what
//! it is told, for every change, is the directory the change happened in, by the
//! identity the directory has for life. That is enough to keep a list of names
//! current without reading a whole tree again: only the directories named are read.
//!
//! Nothing here needs or asks for the rights of an administrator, and nothing is
//! written: the volume is opened to be asked about, with the least access that allows it.

use std::collections::HashSet;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, GetVolumeNameForVolumeMountPointW,
    GetVolumePathNameW, OPEN_EXISTING, SYNCHRONIZE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V1, USN_JOURNAL_DATA_V0,
};
use windows::core::PCWSTR;

use crate::shell::wide;

/// The changes that alter what a directory is seen to hold: something made, deleted,
/// renamed out of it or into it, linked, or given other attributes (hidden is one).
const NAMES_CHANGED: u32 = 0x0000_0100 | 0x0000_0200 | 0x0000_1000 | 0x0000_2000 | 0x0000_8000 | 0x0001_0000;
/// How much of the journal is read in one go.
const READ_AT_ONCE: usize = 64 * 1024;
/// The most that is read to catch up: past this the journal has run so far ahead that
/// reading the tree again is the shorter way.
const MOST_READS: usize = 512;
/// Where the parts of a record lie, by its version: its length, and where the identity
/// of the directory it happened in begins and how long it is.
const HEAD: usize = 8;
const V2_PARENT: (usize, usize) = (16, 8);
const V3_PARENT: (usize, usize) = (24, 16);

/// The journal can no longer say what happened since the place asked from: it was
/// made anew, has dropped that far back, or ran too far ahead to be worth reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost;

/// The change journal of one volume, open to be read.
pub struct Journal {
    volume: HANDLE,
    /// Which journal this is: a volume's journal can be deleted and made anew.
    id: u64,
}

impl Drop for Journal {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed exactly once.
        let _ = unsafe { CloseHandle(self.volume) };
    }
}

impl Journal {
    /// The journal of the volume `path` lies on, and where it stands now: what is
    /// written from here on is what [`Journal::changed_since`] will tell of. `None` for
    /// a volume that keeps no journal (FAT, exFAT, a share on another machine) or that
    /// may not be asked.
    pub fn of(path: &Path) -> Option<(Self, i64)> {
        let name = wide(path).ok()?;
        let (mut root, mut volume) = ([0u16; 262], [0u16; 64]);
        // SAFETY: the name is NUL-terminated and outlives the calls; each buffer is as
        // long as its call is told. The volume is opened for nothing but being asked
        // about, which any user may do.
        let volume = unsafe {
            GetVolumePathNameW(PCWSTR(name.as_ptr()), &mut root).ok()?;
            GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).ok()?;
            // The name ends in a backslash, which would name the volume's top directory.
            let end = volume.iter().position(|unit| *unit == 0)?;
            if end == 0 || volume[end - 1] != u16::from(b'\\') {
                return None;
            }
            volume[end - 1] = 0;
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            CreateFileW(PCWSTR(volume.as_ptr()), (SYNCHRONIZE | FILE_TRAVERSE).0, share, None, OPEN_EXISTING, Default::default(), None)
                .ok()?
        };
        let mut journal = Self { volume, id: 0 };
        let now = journal.state()?;
        journal.id = now.UsnJournalID;
        Some((journal, now.NextUsn))
    }

    fn state(&self) -> Option<USN_JOURNAL_DATA_V0> {
        let mut state = USN_JOURNAL_DATA_V0::default();
        let mut got = 0u32;
        // SAFETY: the volume is open; the answer is written into a struct of the size
        // the call is told.
        let asked = unsafe {
            DeviceIoControl(
                self.volume,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some((&raw mut state).cast()),
                size_of::<USN_JOURNAL_DATA_V0>() as u32,
                Some(&mut got),
                None,
            )
        };
        (asked.is_ok() && got as usize >= size_of::<USN_JOURNAL_DATA_V0>()).then_some(state)
    }

    /// The directories in which names changed since `from`, by the identities they have
    /// on the volume, and where the journal stands now.
    pub fn changed_since(&self, from: i64) -> Result<(HashSet<u128>, i64), Lost> {
        let state = self.state().filter(|state| state.UsnJournalID == self.id).ok_or(Lost)?;
        if from < state.FirstUsn || from > state.NextUsn {
            return Err(Lost);
        }
        let mut changed = HashSet::new();
        let mut at = from;
        let mut buffer = vec![0u8; READ_AT_ONCE];
        for _ in 0..MOST_READS {
            if at >= state.NextUsn {
                return Ok((changed, at));
            }
            let ask = READ_USN_JOURNAL_DATA_V1 {
                StartUsn: at,
                ReasonMask: NAMES_CHANGED,
                ReturnOnlyOnClose: 0,
                Timeout: 0,
                BytesToWaitFor: 0,
                UsnJournalID: self.id,
                MinMajorVersion: 2,
                MaxMajorVersion: 3,
            };
            let mut got = 0u32;
            // SAFETY: the volume is open; the request is a struct of the size the call is
            // told, and the answer is written into a buffer of the length it is told.
            let read = unsafe {
                DeviceIoControl(
                    self.volume,
                    FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                    Some((&raw const ask).cast()),
                    size_of::<READ_USN_JOURNAL_DATA_V1>() as u32,
                    Some(buffer.as_mut_ptr().cast()),
                    buffer.len() as u32,
                    Some(&mut got),
                    None,
                )
            };
            read.map_err(|_| Lost)?;
            let next = parents(buffer.get(..got as usize).ok_or(Lost)?, &mut changed).ok_or(Lost)?;
            if next <= at {
                return Ok((changed, at));
            }
            at = next;
        }
        Err(Lost)
    }
}

/// Reads one answer of the journal: where to read on from, then records one after
/// another. Of each record only the directory it happened in is taken. `None` when the
/// answer is not laid out as an answer is: nothing of it is believed then.
fn parents(answer: &[u8], into: &mut HashSet<u128>) -> Option<i64> {
    let next = i64::from_le_bytes(answer.get(..HEAD)?.try_into().ok()?);
    let mut at = HEAD;
    while at < answer.len() {
        let length = u32::from_le_bytes(answer.get(at..at + 4)?.try_into().ok()?) as usize;
        let major = u16::from_le_bytes(answer.get(at + 4..at + 6)?.try_into().ok()?);
        // A record is at least its fixed part and never runs past the answer.
        let record = answer.get(at..at.checked_add(length)?).filter(|_| length >= HEAD)?;
        let (from, len) = match major {
            2 => V2_PARENT,
            3 => V3_PARENT,
            // A kind of record that tells of no directory (ranges of a file's data).
            _ => {
                at += length;
                continue;
            }
        };
        let mut id = [0u8; 16];
        id[..len].copy_from_slice(record.get(from..from + len)?);
        into.insert(u128::from_le_bytes(id));
        at += length;
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::file_id;

    /// A record of the journal as the file system writes one: its length, its version,
    /// and the identity of the directory at the place that version keeps it.
    fn record(major: u16, parent: u128, length: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; length];
        bytes[..4].copy_from_slice(&(length as u32).to_le_bytes());
        bytes[4..6].copy_from_slice(&major.to_le_bytes());
        let (from, len) = if major == 2 { V2_PARENT } else { V3_PARENT };
        bytes[from..from + len].copy_from_slice(&parent.to_le_bytes()[..len]);
        bytes
    }

    fn answer(next: i64, records: &[Vec<u8>]) -> Vec<u8> {
        next.to_le_bytes().into_iter().chain(records.iter().flatten().copied()).collect()
    }

    #[test]
    fn the_directories_of_an_answer_are_read_whichever_version_its_records_have() {
        let mut found = HashSet::new();
        let next = parents(&answer(700, &[record(2, 0x11, 64), record(3, 0x22 << 64 | 0x33, 80), record(4, 0x44, 64)]), &mut found);
        assert_eq!(next, Some(700));
        assert_eq!(found, HashSet::from([0x11, 0x22 << 64 | 0x33]), "a record of file ranges names no directory");
    }

    #[test]
    fn an_answer_that_is_not_laid_out_as_one_is_not_believed() {
        let mut found = HashSet::new();
        assert_eq!(parents(&[1, 2, 3], &mut found), None, "shorter than its own head");
        let mut long = record(3, 0x22, 80);
        long[..4].copy_from_slice(&4000u32.to_le_bytes());
        assert_eq!(parents(&answer(1, &[long]), &mut found), None, "a record that says it runs past the end");
        let mut none = record(3, 0x22, 80);
        none[..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parents(&answer(1, &[none]), &mut found), None, "a record of no length would never be got past");
        let short = record(3, 0x22, 80)[..30].to_vec();
        let mut cut = answer(1, &[]);
        cut.extend(short.iter().copied().enumerate().map(|(at, byte)| if at == 0 { 30 } else { byte }));
        assert_eq!(parents(&cut, &mut found), None, "a record too short to hold what its version keeps");
        assert_eq!(parents(&answer(9, &[]), &mut found), Some(9), "an answer with no records is one all the same");
    }

    #[test]
    fn a_change_in_a_directory_is_told_by_the_directory_s_own_identity() {
        let dir = std::env::temp_dir().join(format!("loftbar-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("quiet")).expect("dirs");
        // A drive without a journal has nothing to tell: there is nothing to test on it.
        let Some((journal, from)) = Journal::of(&dir) else { return };
        let (own, quiet) = (file_id(&dir).expect("an identity"), file_id(&dir.join("quiet")).expect("an identity"));

        assert_eq!(journal.changed_since(from).map(|(changed, _)| changed.contains(&own)), Ok(false), "nothing has happened yet");
        std::fs::write(dir.join("made.txt"), "x").expect("written");
        let (changed, now) = journal.changed_since(from).expect("the journal reaches back that far");
        assert!(changed.contains(&own), "the directory the file was made in");
        assert!(!changed.contains(&quiet), "and not the one nothing happened in");
        assert!(now > from);

        std::fs::remove_file(dir.join("made.txt")).expect("removed");
        let (changed, _) = journal.changed_since(now).expect("still reaching");
        assert!(changed.contains(&own), "a deletion is told of too");
        assert_eq!(journal.changed_since(i64::MAX), Err(Lost), "a place the journal has not got to");
        assert_eq!(journal.changed_since(-1), Err(Lost), "nor one it no longer keeps");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
