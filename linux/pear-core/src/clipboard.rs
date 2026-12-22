//! The clipboard history store, shared by the recorder (`pear-clipd`) and the clipboard popup.
//!
//! Entries are plain files in a private folder (`$XDG_RUNTIME_DIR/pear/clipboard`, mode 0700), which lives in
//! memory and is emptied when you log out, so copied passwords never reach the disk. A file is
//! `<id>.txt` or `<id>.png`; a pinned entry has an empty `<id>.pin` beside it. Ids grow with time, so
//! sorting by id sorts by age.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Unpinned entries kept; older ones are dropped.
pub const MAX_ENTRIES: usize = 50;
pub const MAX_TEXT: usize = 1_000_000;
pub const MAX_IMAGE: usize = 12_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub kind: Kind,
    pub pinned: bool,
    pub path: PathBuf,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The store in the user's runtime folder.
    pub fn open() -> Store {
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Store { dir: base.join("pear").join("clipboard") }
    }

    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    fn ensure(&self) -> io::Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir)
    }

    /// Pinned entries first, then newest first.
    pub fn entries(&self) -> Vec<Entry> {
        let Ok(read) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut list: Vec<Entry> = read
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let id: u64 = path.file_stem()?.to_str()?.parse().ok()?;
                let kind = match path.extension()?.to_str()? {
                    "txt" => Kind::Text,
                    "png" => Kind::Image,
                    _ => return None,
                };
                let pinned = path.with_extension("pin").exists();
                Some(Entry { id, kind, pinned, path })
            })
            .collect();
        list.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.id.cmp(&a.id)));
        list
    }

    pub fn add_text(&self, text: &str) -> io::Result<bool> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Ok(false);
        }
        self.add(Kind::Text, text.as_bytes())
    }

    pub fn add_image(&self, png: &[u8]) -> io::Result<bool> {
        if png.len() > MAX_IMAGE || image_size_of(png).is_none() {
            return Ok(false);
        }
        self.add(Kind::Image, png)
    }

    /// Adds an entry. Copying something already in the history moves it to the top and keeps its pin.
    fn add(&self, kind: Kind, bytes: &[u8]) -> io::Result<bool> {
        self.ensure()?;
        let entries = self.entries();
        let mut pinned = false;
        for old in entries.iter().filter(|e| e.kind == kind) {
            if fs::read(&old.path).is_ok_and(|b| b == bytes) {
                pinned = old.pinned;
                self.remove(old.id);
            }
        }
        let newest = self.entries().iter().map(|e| e.id).max().unwrap_or(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0);
        let id = now.max(newest + 1);
        let ext = if kind == Kind::Text { "txt" } else { "png" };
        let path = self.dir.join(format!("{id}.{ext}"));
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
            f.write_all(bytes)?;
        }
        if pinned {
            fs::write(path.with_extension("pin"), b"")?;
        }
        self.prune();
        Ok(true)
    }

    pub fn set_pinned(&self, id: u64, pinned: bool) {
        if let Some(e) = self.entries().into_iter().find(|e| e.id == id) {
            let marker = e.path.with_extension("pin");
            if pinned {
                let _ = fs::write(marker, b"");
            } else {
                let _ = fs::remove_file(marker);
            }
        }
    }

    pub fn remove(&self, id: u64) {
        for ext in ["txt", "png", "pin"] {
            let _ = fs::remove_file(self.dir.join(format!("{id}.{ext}")));
        }
    }

    /// "Clear History (keeps pinned)".
    pub fn clear_unpinned(&self) {
        for e in self.entries().into_iter().filter(|e| !e.pinned) {
            self.remove(e.id);
        }
    }

    fn prune(&self) {
        let unpinned: Vec<Entry> = self.entries().into_iter().filter(|e| !e.pinned).collect();
        for old in unpinned.iter().skip(MAX_ENTRIES) {
            self.remove(old.id);
        }
    }
}

pub fn read_text(entry: &Entry) -> String {
    fs::read(&entry.path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

fn image_size_of(png: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 24 || png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        return None;
    }
    let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let (w, h) = (be(&png[16..20]), be(&png[20..24]));
    (w > 0 && h > 0).then_some((w, h))
}

/// Width and height of a stored PNG.
pub fn image_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 24];
    fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    image_size_of(&head)
}

/// Whether copied text is just a web address (the "Links" tab).
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("ftp://") || t.starts_with("www.")) && !t.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn store() -> Store {
        let dir = std::env::temp_dir().join(format!("pear-clip-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&dir);
        Store::at(dir)
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0]);
        v
    }

    #[test]
    fn newest_first_and_text_round_trips() {
        let s = store();
        assert!(s.add_text("first").unwrap());
        assert!(s.add_text("second").unwrap());
        let e = s.entries();
        assert_eq!(e.iter().map(read_text).collect::<Vec<_>>(), vec!["second", "first"]);
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn blank_and_oversized_text_is_ignored() {
        let s = store();
        assert!(!s.add_text("   \n").unwrap());
        assert!(!s.add_text(&"x".repeat(MAX_TEXT + 1)).unwrap());
        assert!(s.entries().is_empty());
    }

    #[test]
    fn copying_again_moves_it_to_the_top_without_duplicating() {
        let s = store();
        s.add_text("a").unwrap();
        s.add_text("b").unwrap();
        s.add_text("a").unwrap();
        assert_eq!(s.entries().iter().map(read_text).collect::<Vec<_>>(), vec!["a", "b"]);
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn pinned_entries_stay_on_top_and_survive_clear_and_recopy() {
        let s = store();
        s.add_text("keep").unwrap();
        let keep = s.entries()[0].id;
        s.set_pinned(keep, true);
        s.add_text("newer").unwrap();
        assert_eq!(s.entries().iter().map(read_text).collect::<Vec<_>>(), vec!["keep", "newer"]);
        s.clear_unpinned();
        assert_eq!(s.entries().iter().map(read_text).collect::<Vec<_>>(), vec!["keep"]);
        s.add_text("keep").unwrap(); // copied again: still pinned
        assert!(s.entries()[0].pinned);
        s.set_pinned(s.entries()[0].id, false);
        assert!(!s.entries()[0].pinned);
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn remove_deletes_an_entry_and_its_pin() {
        let s = store();
        s.add_text("x").unwrap();
        let id = s.entries()[0].id;
        s.set_pinned(id, true);
        s.remove(id);
        assert!(s.entries().is_empty());
        assert!(fs::read_dir(&s.dir).unwrap().next().is_none(), "no pin marker left behind");
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn only_the_newest_fifty_unpinned_are_kept() {
        let s = store();
        for i in 0..(MAX_ENTRIES + 7) {
            s.add_text(&format!("item {i}")).unwrap();
        }
        let e = s.entries();
        assert_eq!(e.len(), MAX_ENTRIES);
        assert_eq!(read_text(&e[0]), format!("item {}", MAX_ENTRIES + 6));
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn images_need_to_be_pngs_and_report_their_size() {
        let s = store();
        assert!(!s.add_image(b"not a png at all, just some text bytes!").unwrap());
        assert!(s.add_image(&png(905, 240)).unwrap());
        let e = &s.entries()[0];
        assert_eq!(e.kind, Kind::Image);
        assert_eq!(image_size(&e.path), Some((905, 240)));
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn the_folder_and_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let s = store();
        s.add_text("secret").unwrap();
        let dir_mode = fs::metadata(&s.dir).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(&s.entries()[0].path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
        let _ = fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn links_are_web_addresses_without_spaces() {
        assert!(is_link("https://github.com/guruswarupa/PearUI"));
        assert!(is_link("  http://x.y/z  "));
        assert!(is_link("www.example.com"));
        assert!(!is_link("see https://x.y"));
        assert!(!is_link("hello"));
    }
}
