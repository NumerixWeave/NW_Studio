//! What is in a folder, before it is sent and after it was fetched.

use serde::Serialize;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const MOST_ENTRIES: u64 = 2_000_000;
const LARGEST: usize = 8;
const MOST_NAMES: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct File {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Held {
    /// Files and links.
    pub files: u64,
    pub bytes: u64,
    /// Not followed.
    pub links: u64,
    /// Neither file, folder nor link.
    pub special: u64,
    /// Of these, files right in the folder whose name begins with a dot: notes of the cluster program.
    pub notes: u64,
    pub notes_bytes: u64,
    /// Of these, files in a folder of [`is_for_cut`]: only a part of them has arrived.
    pub cut: u64,
    pub cut_bytes: u64,
    /// Where the first of them would be when they were whole.
    pub cut_names: Vec<String>,
    pub largest: Vec<File>,
}

impl Held {
    /// Files and bytes that a fetch has brought whole.
    pub fn whole(&self) -> (u64, u64) {
        (
            self.files - self.notes - self.cut,
            self.bytes - self.notes_bytes - self.cut_bytes,
        )
    }
}

/// Whether a cluster program keeps unfinished files in a folder of this name, by the contract with it.
pub fn is_for_cut(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    name.starts_with(b".") && name.ends_with(b"-partial")
}

/// Remove the unfinished files that a fetch has left below a folder. Links are not followed.
pub fn remove_cut(folder: &Path) -> std::io::Result<()> {
    let mut pending = vec![folder.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            match is_for_cut(&entry.file_name()) {
                true => std::fs::remove_dir_all(entry.path())?,
                false => pending.push(entry.path()),
            }
        }
    }
    Ok(())
}

/// Count a folder. Links are not followed. Unlike a measurement for information, anything that cannot
/// be read is an error.
pub fn look(folder: &Path) -> Result<Held, String> {
    let about = |path: &Path, e: std::io::Error| format!("{} cannot be read: {e}", path.display());
    let mut held = Held::default();
    let mut pending = vec![folder.to_path_buf()];
    let mut seen = 0;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).map_err(|e| about(&directory, e))? {
            let entry = entry.map_err(|e| about(&directory, e))?;
            let path = entry.path();
            // Of the entry itself, not of what a link points to.
            let found = entry.metadata().map_err(|e| about(&path, e))?;
            seen += 1;
            if seen > MOST_ENTRIES {
                return Err(format!("{} has too many files.", folder.display()));
            }
            if found.is_dir() {
                pending.push(path);
            } else if found.is_symlink() {
                held.files += 1;
                held.links += 1;
            } else if found.is_file() {
                held.files += 1;
                held.bytes += found.len();
                let is_hidden = entry.file_name().as_encoded_bytes().starts_with(b".");
                if directory == folder && is_hidden {
                    held.notes += 1;
                    held.notes_bytes += found.len();
                }
                let inside = path.strip_prefix(folder).unwrap_or(&path);
                let is_cut = |above: &Path| above.iter().any(is_for_cut);
                if inside.parent().is_some_and(is_cut) {
                    held.cut += 1;
                    held.cut_bytes += found.len();
                    if held.cut_names.len() < MOST_NAMES {
                        let name: PathBuf =
                            inside.iter().filter(|part| !is_for_cut(part)).collect();
                        let name = name.to_string_lossy();
                        held.cut_names.push(super::answers::plain(&name, 300));
                    }
                }
                keep_largest(&mut held.largest, found.len(), || {
                    super::answers::plain(&inside.to_string_lossy(), 300)
                });
            } else {
                held.special += 1;
            }
        }
    }
    held.cut_names.sort();
    Ok(held)
}

fn keep_largest(largest: &mut Vec<File>, bytes: u64, path: impl Fn() -> String) {
    let at = largest.partition_point(|file| file.bytes >= bytes);
    if at < LARGEST {
        let path = path();
        largest.insert(at, File { path, bytes });
        largest.truncate(LARGEST);
    }
}

/// Bytes that the user can still write there; `None` where that is not known.
#[cfg(unix)]
pub fn free(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut found = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends with a zero, and `found` is read only when the call has filled it.
    let found = unsafe {
        if libc::statvfs(path.as_ptr(), found.as_mut_ptr()) != 0 {
            return None;
        }
        found.assume_init()
    };
    #[allow(clippy::unnecessary_cast)] // The types differ between systems.
    (found.f_bavail as u64).checked_mul(found.f_frsize as u64)
}

#[cfg(not(unix))]
pub fn free(_folder: &Path) -> Option<u64> {
    None
}
