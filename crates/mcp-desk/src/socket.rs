//! A Unix domain socket (Linux), in place of the named pipe of Windows (`pipe`).
//!
//! It is in a folder that only that user can enter (`/run/user/<uid>/<channel of the app>`, or
//! `/tmp/<channel>-<uid>` if there is none). `XDG_RUNTIME_DIR` is not looked at, because AI apps may pass
//! only fixed environment variables such as `HOME` to the relay, and the app and the relay would look in
//! different places.
//!
//! There are 3 protections: checking the owner and the permissions of the folder, giving the socket the
//! permissions 0600, and checking the user at the other end.

use std::fs::{DirBuilder, File, Permissions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

const FILE: &str = "mcp.sock";

/// The number of the current user. Found as the peer number of a socket connected to itself (so as not to use
/// `unsafe`). Call inside tokio.
fn own_uid() -> io::Result<u32> {
    Ok(UnixStream::pair()?.0.peer_cred()?.uid())
}

/// Whether the other end is a process of the same user.
pub fn is_same_user(s: &UnixStream) -> io::Result<bool> {
    Ok(s.peer_cred()?.uid() == own_uid()?)
}

/// The place of the socket of this user. Makes the folder if there is none. Call inside tokio.
pub fn socket_path(channel: &str) -> io::Result<PathBuf> {
    let uid = own_uid()?;
    let run = PathBuf::from(format!("/run/user/{uid}"));
    let owned = std::fs::symlink_metadata(&run).is_ok_and(|m| m.is_dir() && m.uid() == uid);
    let dir = if owned { run.join(channel) } else { PathBuf::from(format!("/tmp/{channel}-{uid}")) };
    private_dir(&dir, uid)?;
    Ok(dir.join(FILE))
}

/// Prepares a folder that other users cannot enter. If it already exists, checks that it belongs to the
/// current user and is not open to others (in `/tmp`, another user could make one with the same name first).
fn private_dir(dir: &Path, uid: u32) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // Does not follow links
    let m = std::fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.uid() != uid || m.permissions().mode() & 0o077 != 0 {
        let text = format!("{} is not a private folder of this user", dir.display());
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, text));
    }
    Ok(())
}

/// The listener. While it lives, nothing else can listen at the same place.
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
    /// The lock that lets only one listen when two windows of the app are started. The OS releases it even if
    /// the process crashes.
    _lock: File,
}

impl Server {
    /// Listens at `path`. `AddrInUse` if another process is listening.
    pub fn bind(path: &Path) -> io::Result<Self> {
        let lock = File::options().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::AddrInUse.into()),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        // The lock was obtained, so a socket that is still there belongs to an app that crashed before
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, Permissions::from_mode(0o600))?;
        Ok(Self { listener, path: path.to_path_buf(), _lock: lock })
    }

    /// Waits for a connection. Those of other users are cut, and it waits for the next.
    pub async fn accept(&self) -> io::Result<UnixStream> {
        loop {
            let (s, _) = self.listener.accept().await?;
            if is_same_user(&s)? {
                return Ok(s);
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_private_folder_is_used() {
        let uid = own_uid().unwrap();
        let d = std::env::temp_dir().join(format!("mcp-desk-socket-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        private_dir(&d, uid).unwrap();
        private_dir(&d, uid).unwrap();
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(private_dir(&d, uid + 1).is_err(), "ほかのユーザーのフォルダ");
        let link = d.join("link");
        std::os::unix::fs::symlink(&d, &link).unwrap();
        assert!(private_dir(&link, uid).is_err(), "リンク");
        std::fs::set_permissions(&d, Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(&d, uid).is_err(), "ほかのユーザーに開いている");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[tokio::test]
    async fn a_socket_left_behind_is_replaced_but_a_live_one_is_not() {
        let d = std::env::temp_dir().join(format!("mcp-desk-socket-bind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        private_dir(&d, own_uid().unwrap()).unwrap();
        let p = d.join(FILE);
        // A socket left by an app that crashed
        drop(std::os::unix::net::UnixListener::bind(&p).unwrap());
        assert!(p.exists());
        let s = Server::bind(&p).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(Server::bind(&p).err().unwrap().kind(), io::ErrorKind::AddrInUse);
        let (c, a) = tokio::join!(UnixStream::connect(&p), s.accept());
        assert!(is_same_user(&c.unwrap()).unwrap() && is_same_user(&a.unwrap()).unwrap());
        drop(s);
        assert!(!p.exists());
        Server::bind(&p).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
}
