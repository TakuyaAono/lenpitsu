//! Where the "Version history" of documents is kept. There is a folder per document, in the form of git (a
//! bare repository).
//!
//! - One version is one commit. Its contents are the files in an EPUB with the manuscript only. Files with
//!   the same contents (pictures that did not change and so on) are stored only once
//! - Each version has its own reference (`refs/versions/<time>-<start of the commit>`), and commits are not
//!   linked to each other. Two Lenpitsu keeping versions at the same time do not write the same file, so
//!   neither deletes the versions of the other, and if one breaks the others can still be read
//! - Contents, commit and reference are written in this order. Something that crashed on the way has no
//!   reference, so it does not appear in the list
//!
//! The words of git are not shown on screen. There is no network access.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use gix_hash::ObjectId;
use gix_object::tree::{Entry as TreeEntry, EntryKind};
use gix_object::{CommitRef, Kind, Tree, TreeRef, Write as _, WriteTo};
use gix_odb::loose::Store;

const HASH: gix_hash::Kind = gix_hash::Kind::Sha1;

/// The record attached to a version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// The note (1 line).
    pub note: String,
    /// Number of characters.
    pub chars: usize,
    /// Digest of the contents, for comparing whether they are the same.
    pub digest: String,
    /// The file name when kept.
    pub file: String,
    /// Kept automatically before going back.
    pub before_back: bool,
}

/// One item of the list. Even for a broken version, the time is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// The time it was kept (milliseconds from 1970).
    pub at: u64,
    pub info: Option<Info>,
}

/// The history of one document.
#[derive(Clone, Debug)]
pub struct History {
    dir: PathBuf,
}

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

impl History {
    /// `dir` is the folder of the document. It is not made until something is kept.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn refs(&self) -> PathBuf {
        self.dir.join("refs").join("versions")
    }

    fn store(&self) -> Store {
        Store::at(self.dir.join("objects"), HASH)
    }

    /// The list, newest first. Empty if nothing has been kept yet. An error if it does not have the form of a
    /// history.
    pub fn list(&self) -> io::Result<Vec<Entry>> {
        self.try_list().or_else(|_| {
            // Another Lenpitsu may be making it right now
            std::thread::sleep(std::time::Duration::from_millis(30));
            self.try_list()
        })
    }

    fn try_list(&self) -> io::Result<Vec<Entry>> {
        let head = fs::read(self.dir.join("HEAD"));
        let dir = match (fs::read_dir(self.refs()), head) {
            (Ok(d), Ok(h)) if h.starts_with(b"ref: ") => d,
            // It crashed while keeping the first version. There is no version yet
            (Ok(_), Err(e)) if e.kind() == io::ErrorKind::NotFound && is_empty(&self.refs())? => return Ok(Vec::new()),
            (Err(e), Err(_)) if e.kind() == io::ErrorKind::NotFound && !self.dir.join("objects").exists() => return Ok(Vec::new()),
            (Err(e), _) | (_, Err(e)) => return Err(e),
            _ => return Err(bad("HEAD")),
        };
        let mut out = Vec::new();
        for f in dir {
            let Ok(id) = f?.file_name().into_string() else { continue };
            let Some(at) = time_of(&id) else { continue };
            let info = self.commit(&id).ok().map(|c| c.1);
            out.push(Entry { id, at, info });
        }
        out.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(out)
    }

    /// Keeps a version. `epub` is an EPUB with the manuscript only.
    pub fn keep(&self, epub: &[u8], info: &Info, at: u64) -> io::Result<Entry> {
        self.list()?;
        self.prepare()?;
        let store = self.store();
        let mut files = Vec::new();
        let mut zip = zip::ZipArchive::new(Cursor::new(epub)).map_err(bad)?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(bad)?;
            let name = f.name().map_err(bad)?.to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data)?;
            files.push((name, put(&store, Kind::Blob, &data)?));
        }
        let tree = put_tree(&store, files)?;
        let mut commit = format!("tree {tree}\n");
        for who in ["author", "committer"] {
            commit.push_str(&format!("{who} Lenpitsu <> {} +0000\n", at / 1000));
        }
        let one_line = |s: &str| s.replace(['\r', '\n'], " ");
        commit.push_str(&format!("\n{}\n\n", one_line(&info.note)));
        commit.push_str(&format!("chars: {}\ndigest: {}\nfile: {}\n", info.chars, one_line(&info.digest), one_line(&info.file)));
        if info.before_back {
            commit.push_str("kind: before-back\n");
        }
        let commit = put(&store, Kind::Commit, commit.as_bytes())?;
        let id = format!("{at:013}-{}", commit.to_hex_with_len(12));
        write_atomic(&self.refs().join(&id), format!("{commit}\n").as_bytes())?;
        // Check that it can be read before reporting that it was kept
        self.read(&id)?;
        Ok(Entry { id, at, info: Some(info.clone()) })
    }

    /// Turns the contents of a version back into an EPUB.
    pub fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        let (tree, _) = self.commit(id)?;
        let store = self.store();
        let mut files = BTreeMap::new();
        gather(&store, tree, "", &mut files)?;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let first = files.remove_entry("mimetype");
        for (name, data) in first.into_iter().chain(files) {
            w.start_file(name, plain).map_err(bad)?;
            w.write_all(&data)?;
        }
        Ok(w.finish().map_err(bad)?.into_inner())
    }

    fn commit(&self, id: &str) -> io::Result<(ObjectId, Info)> {
        if time_of(id).is_none() {
            return Err(bad("id"));
        }
        let hex = fs::read_to_string(self.refs().join(id))?;
        let commit = ObjectId::from_hex(hex.trim().as_bytes()).map_err(bad)?;
        let data = get(&self.store(), &commit, Kind::Commit)?;
        let c = CommitRef::from_bytes(&data, HASH).map_err(bad)?;
        let message = String::from_utf8(c.message.to_vec()).map_err(bad)?;
        let mut lines = message.lines();
        let mut info = Info { note: lines.next().unwrap_or_default().into(), ..Info::default() };
        for l in lines {
            match l.split_once(": ") {
                Some(("chars", v)) => info.chars = v.parse().map_err(bad)?,
                Some(("digest", v)) => info.digest = v.into(),
                Some(("file", v)) => info.file = v.into(),
                Some(("kind", v)) => info.before_back = v == "before-back",
                _ => {}
            }
        }
        Ok((c.tree(), info))
    }

    /// Makes the place.
    fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(self.refs())?;
        fs::create_dir_all(self.dir.join("refs").join("heads"))?;
        fs::create_dir_all(self.dir.join("objects"))?;
        let head = self.dir.join("HEAD");
        if !head.exists() {
            let all = write_atomic(&self.dir.join("config"), b"[core]\n\trepositoryformatversion = 0\n\tbare = true\n")
                .and_then(|()| write_atomic(&head, b"ref: refs/heads/main\n"));
            // If another Lenpitsu making it at the same time has finished writing, that is fine
            if all.is_err() && !head.exists() {
                return all;
            }
        }
        Ok(())
    }
}

fn is_empty(dir: &Path) -> io::Result<bool> {
    match fs::read_dir(dir) {
        Ok(mut d) => Ok(d.next().is_none()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

/// Reads the time from the name of a version. `None` if the form differs (a half-written file and so on).
fn time_of(id: &str) -> Option<u64> {
    let (at, hash) = id.split_once('-')?;
    let ok = at.len() == 13 && hash.len() == 12 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| at.parse().ok())?
}

fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let part = path.with_extension(format!("{}-{}.part", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let mut f = fs::File::create(&part)?;
    let done = f.write_all(data).and_then(|()| f.sync_all());
    drop(f);
    let done = done.and_then(|()| fs::rename(&part, path));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Stores contents. Nothing is added if the same contents are already there. If those are broken, writes them
/// again.
fn put(store: &Store, kind: Kind, data: &[u8]) -> io::Result<ObjectId> {
    let id = gix_object::compute_hash(HASH, kind, data).map_err(bad)?;
    if store.contains(&id) {
        if get(store, &id, kind).is_ok_and(|d| d == data) {
            return Ok(id);
        }
        let path = store.object_path(&id);
        let mut p = fs::metadata(&path)?.permissions();
        #[expect(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&path, p)?;
        fs::remove_file(&path)?;
    }
    store.write_buf(kind, data).map_err(bad)
}

fn get(store: &Store, id: &ObjectId, kind: Kind) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let found = store.try_find(id, &mut buf).map_err(bad)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    if found.kind != kind || gix_object::compute_hash(HASH, kind, found.data).map_err(bad)? != *id {
        return Err(bad(id));
    }
    Ok(found.data.to_vec())
}

/// Stores names of the form `a/b/c` grouped by folder.
fn put_tree(store: &Store, files: Vec<(String, ObjectId)>) -> io::Result<ObjectId> {
    let mut entries = Vec::new();
    let mut dirs: BTreeMap<String, Vec<(String, ObjectId)>> = BTreeMap::new();
    for (name, oid) in files {
        match name.split_once('/') {
            Some((_, "")) => {}
            Some((dir, rest)) => dirs.entry(dir.into()).or_default().push((rest.into(), oid)),
            None => entries.push(TreeEntry { mode: EntryKind::Blob.into(), filename: name.into(), oid }),
        }
    }
    for (dir, files) in dirs {
        entries.push(TreeEntry { mode: EntryKind::Tree.into(), filename: dir.into(), oid: put_tree(store, files)? });
    }
    entries.sort();
    let mut data = Vec::new();
    Tree { entries }.write_to(&mut data)?;
    put(store, Kind::Tree, &data)
}

fn gather(store: &Store, tree: ObjectId, at: &str, out: &mut BTreeMap<String, Vec<u8>>) -> io::Result<()> {
    let data = get(store, &tree, Kind::Tree)?;
    for e in TreeRef::from_bytes(&data, HASH).map_err(bad)?.entries {
        let name = format!("{at}{}", std::str::from_utf8(e.filename).map_err(bad)?);
        if e.mode.is_tree() {
            gather(store, e.oid.to_owned(), &format!("{name}/"), out)?;
        } else {
            out.insert(name, get(store, &e.oid.to_owned(), Kind::Blob)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("pw-history-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            Self(d)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn epub(text: &str) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let picture = vec![7u8; 5000];
        for (n, d) in [("mimetype", "application/epub+zip".as_bytes()), ("flow/text/ch001.xhtml", text.as_bytes()), ("images/絵.png", &picture)] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn text(epub: &[u8]) -> String {
        let mut z = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
        assert_eq!(z.by_index(0).unwrap().name().unwrap(), "mimetype");
        let mut s = String::new();
        z.by_name("flow/text/ch001.xhtml").unwrap().read_to_string(&mut s).unwrap();
        s
    }

    fn info(note: &str) -> Info {
        Info { note: note.into(), chars: 3, digest: "abc".into(), file: "小説: 1.epub".into(), before_back: note == "前" }
    }

    fn objects(dir: &Path) -> Vec<PathBuf> {
        let dirs = fs::read_dir(dir.join("objects")).unwrap().map(|d| d.unwrap().path()).filter(|d| d.is_dir());
        dirs.flat_map(|d| fs::read_dir(d).unwrap().map(|f| f.unwrap().path())).collect()
    }

    #[test]
    fn versions_come_back() {
        let d = Dir::new("back");
        let h = History::at(&d.0);
        assert_eq!(h.list().unwrap(), []);
        assert!(!d.0.exists(), "見るだけでは作らない");
        let a = h.keep(&epub("一"), &info("書き始め"), 1_798_000_000_001).unwrap();
        let first = objects(&d.0).len();
        let b = h.keep(&epub("二"), &info("前"), 1_798_000_000_002).unwrap();
        assert_eq!(h.list().unwrap(), [b.clone(), a.clone()]);
        assert_eq!((text(&h.read(&a.id).unwrap()), text(&h.read(&b.id).unwrap())), ("一".into(), "二".into()));
        // Pictures, mimetype and images that did not change are not added: only the text, text, flow, the
        // root and the commit
        assert_eq!(objects(&d.0).len(), first + 5);
        assert!(h.read("../../HEAD").is_err());
    }

    /// If one version breaks, the others can be used. Broken contents are written again the next time the
    /// same thing is kept.
    #[test]
    fn one_broken_version() {
        let d = Dir::new("broken");
        let h = History::at(&d.0);
        let a = h.keep(&epub("一"), &info("a"), 1_798_000_000_001).unwrap();
        let b = h.keep(&epub("二"), &info("b"), 1_798_000_000_002).unwrap();
        fs::write(h.refs().join(&a.id), "zzz").unwrap();
        fs::write(h.refs().join("1798000000003-abcdefabcdef.77.part"), "書きかけ").unwrap();
        let l = h.list().unwrap();
        assert_eq!((l.len(), &l[0], &l[1].info, l[1].at), (2, &b, &None, a.at));
        assert!(h.read(&a.id).is_err());
        for f in objects(&d.0) {
            let mut p = fs::metadata(&f).unwrap().permissions();
            #[expect(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            fs::set_permissions(&f, p).unwrap();
            fs::write(&f, "").unwrap();
        }
        assert!(h.read(&b.id).is_err());
        let c = h.keep(&epub("二"), &info("c"), 1_798_000_000_004).unwrap();
        assert_eq!(text(&h.read(&c.id).unwrap()), "二");
    }

    /// If it does not have the form of a history, it is reported as unreadable, and nothing is kept in it.
    #[test]
    fn unreadable_history_is_left_alone() {
        let d = Dir::new("unreadable");
        let h = History::at(&d.0);
        // One that crashed while keeping the first version
        fs::create_dir_all(h.refs()).unwrap();
        assert_eq!(h.list().unwrap(), []);
        h.keep(&epub("一"), &info("a"), 1_798_000_000_001).unwrap();
        fs::write(d.0.join("HEAD"), "?").unwrap();
        assert!(h.list().is_err());
        assert!(h.keep(&epub("二"), &info("b"), 1_798_000_000_002).is_err());
        fs::write(d.0.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(h.list().unwrap().len(), 1);
        fs::remove_dir_all(d.0.join("refs")).unwrap();
        assert!(h.list().is_err());
    }

    #[test]
    fn two_at_the_same_time() {
        let d = Dir::new("two");
        std::thread::scope(|s| {
            for t in 0..2u64 {
                let h = History::at(&d.0);
                s.spawn(move || {
                    for i in 0..10 {
                        h.keep(&epub(&format!("{t} {i}")), &info("x"), 1_798_000_000_000 + i).unwrap();
                    }
                });
            }
        });
        let h = History::at(&d.0);
        let l = h.list().unwrap();
        assert_eq!(l.len(), 20);
        assert!(l.iter().all(|e| h.read(&e.id).is_ok()));
    }
}
