//! The place where a program in a terminal finds the running Studio: a socket in a folder that only
//! the user can open.
//!
//! The place depends on the user alone. Programs often start their servers with a small environment
//! of their own, so nothing else could be the same on both sides.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use tokio::net::{UnixListener, UnixStream};

/// Names another folder, for tests.
pub const FOLDER: &str = "NW_STUDIO_AGENT_FOLDER";
const SOCKET: &str = "agent";
/// Held by the Studio that listens. The system lets go of it also after a crash.
const LOCK: &str = "owner";
/// The longest path of a socket on macOS. Linux takes four bytes more.
const LONGEST: usize = 103;

/// This user, as the system knows it.
fn user() -> u32 {
    // SAFETY: always succeeds and changes nothing.
    unsafe { libc::geteuid() }
}

pub fn folder() -> PathBuf {
    if let Some(folder) = std::env::var_os(FOLDER).filter(|folder| !folder.is_empty()) {
        return folder.into();
    }
    let usual = if cfg!(target_os = "macos") {
        std::env::home_dir().map(|home| {
            home.join("Library/Application Support/com.numerixweave.studio")
                .join("terminal")
        })
    } else {
        // Of one computer only, also when several share a home folder.
        let own = PathBuf::from(format!("/run/user/{}", user()));
        check(&own).is_ok().then(|| own.join("nw-studio"))
    };
    usual
        .filter(|folder| fits(folder))
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/nw-studio-{}", user())))
}

fn fits(folder: &Path) -> bool {
    folder.join(SOCKET).as_os_str().as_bytes().len() <= LONGEST
}

/// Whether the folder is one that nobody else can put something into, or look into.
fn check(folder: &Path) -> Result<(), String> {
    let name = folder.display();
    let found = folder
        .symlink_metadata()
        .map_err(|e| format!("{name} is not available: {e}"))?;
    if !found.is_dir() {
        return Err(format!("{name} is not a folder."));
    }
    if found.uid() != user() {
        return Err(format!("{name} belongs to another user."));
    }
    if found.mode() & 0o077 != 0 {
        return Err(format!(
            "{name} can be opened by other users, so Studio does not use it. Run this in a \
             terminal: chmod 700 '{name}'"
        ));
    }
    Ok(())
}

/// The socket of this Studio. It is gone when this is dropped.
pub struct Claim {
    socket: PathBuf,
    /// Tells the socket from one that somebody else has put in its place.
    inode: u64,
    lock: File,
}

/// Take the address for this Studio. What a crashed one has left there is replaced.
pub fn claim(folder: &Path) -> Result<(Claim, UnixListener), String> {
    let why = |e: std::io::Error| format!("The connection for terminals did not open: {e}");
    if !fits(folder) {
        return Err(format!("{} is too long for a socket.", folder.display()));
    }
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(folder).map_err(why)?;
    check(folder)?;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false).mode(0o600);
    options.custom_flags(libc::O_NOFOLLOW);
    let lock = options.open(folder.join(LOCK)).map_err(why)?;
    // SAFETY: the file is open for as long as its number is used.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = std::io::Error::last_os_error();
        return Err(match error.kind() {
            ErrorKind::WouldBlock => {
                "Another NumerixWeave Studio is open and has the connection for terminals. Close \
                 it first."
                    .into()
            }
            _ => why(error),
        });
    }
    let socket = folder.join(SOCKET);
    match socket.symlink_metadata() {
        Ok(found) if found.file_type().is_socket() => {
            std::fs::remove_file(&socket).map_err(why)?;
        }
        Ok(_) => {
            return Err(format!(
                "{} is in the way of the connection for terminals. Move it to another place.",
                socket.display()
            ))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(why(e)),
    }
    let listener = UnixListener::bind(&socket).map_err(why)?;
    let inode = socket.symlink_metadata().map_err(why)?.ino();
    let claim = Claim {
        socket,
        inode,
        lock,
    };
    Ok((claim, listener))
}

impl Claim {
    /// False when the socket was removed, for example by a program that cleans up old files.
    pub fn is_there(&self) -> bool {
        let found = self.socket.symlink_metadata();
        found.is_ok_and(|found| found.ino() == self.inode)
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if self.is_there() {
            let _ = std::fs::remove_file(&self.socket);
        }
        // Closing the file is not enough while a program that is being started has a copy of it.
        // SAFETY: the file is open for as long as its number is used.
        unsafe { libc::flock(self.lock.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// The other side is a program of this user.
pub fn is_own(stream: &UnixStream) -> bool {
    stream.peer_cred().is_ok_and(|peer| peer.uid() == user())
}

/// Reach the running Studio. `Ok(None)` when there is none; an error when the place is not safe.
pub async fn connect(folder: &Path) -> Result<Option<UnixStream>, String> {
    if folder.symlink_metadata().is_err() {
        return Ok(None);
    }
    check(folder)?;
    let stream = UnixStream::connect(folder.join(SOCKET)).await;
    Ok(stream.ok().filter(is_own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn one_studio_owns_the_address_and_a_crash_does_not_block_it() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("a/terminal");
        assert!(connect(&place).await.unwrap().is_none());
        let (claim, _listener) = super::claim(&place).unwrap();
        assert!(claim.is_there());
        assert!(connect(&place).await.unwrap().is_some());
        let Err(why) = super::claim(&place) else {
            panic!("two have it");
        };
        assert!(why.contains("Another NumerixWeave Studio"), "{why}");
        drop(claim);
        assert!(!place.join(SOCKET).exists());
        // What a crash leaves: a socket on which nobody listens, and a lock that nobody holds.
        drop(std::os::unix::net::UnixListener::bind(place.join(SOCKET)).unwrap());
        assert!(place.join(SOCKET).exists());
        assert!(connect(&place).await.unwrap().is_none());
        let (_claim, _listener) = super::claim(&place).unwrap();
        assert!(connect(&place).await.unwrap().is_some());
    }

    /// A program that starts at that moment has a copy of the open lock for a short time.
    #[tokio::test]
    async fn a_copy_of_the_lock_does_not_keep_the_address() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("terminal");
        let (claim, _listener) = super::claim(&place).unwrap();
        let _copy = claim.lock.try_clone().unwrap();
        drop(claim);
        assert!(super::claim(&place).is_ok());
    }

    #[tokio::test]
    async fn a_folder_that_others_can_open_is_not_used() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("terminal");
        let (claim, _listener) = super::claim(&place).unwrap();
        for mode in [0o755, 0o710, 0o707] {
            std::fs::set_permissions(&place, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(connect(&place).await.unwrap_err().contains("chmod 700"));
        }
        drop(claim);
        assert!(super::claim(&place).is_err());
        std::fs::set_permissions(&place, std::fs::Permissions::from_mode(0o700)).unwrap();
        // A link could lead anywhere.
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(&place, &link).unwrap();
        assert!(connect(&link).await.is_err());
        assert!(super::claim(&place).is_ok());
    }

    #[test]
    fn the_address_is_short_enough_for_a_socket() {
        assert!(fits(&folder()));
        assert!(!fits(Path::new(&format!("/{}", "a".repeat(100)))));
    }

    #[tokio::test]
    async fn only_a_socket_is_replaced_and_no_link_is_followed() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("t");
        drop(super::claim(&place).unwrap());
        std::fs::write(place.join(super::SOCKET), "mine").unwrap();
        assert!(super::claim(&place).is_err());
        assert_eq!(std::fs::read(place.join(super::SOCKET)).unwrap(), b"mine");
        std::fs::remove_file(place.join(super::SOCKET)).unwrap();
        let (lock, other) = (place.join(super::LOCK), folder.path().join("other"));
        std::fs::remove_file(&lock).unwrap();
        std::os::unix::fs::symlink(&other, &lock).unwrap();
        assert!(super::claim(&place).is_err());
        assert!(!other.exists());
    }
}
