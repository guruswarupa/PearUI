//! The file-system side of Finder, with no GTK in it: reading a folder, sorting it the way Finder does (folders
//! first, names in natural order), sizes and copies. Kept apart so it can be tested on its own.

use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// A real path, or for the Trash a `trash:///name` address.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since 1970 (the deletion date in the Trash).
    pub modified: i64,
    pub kind: String,
    /// Only in the Trash: where the item was before.
    pub original: Option<String>,
    /// Only for drives and other places in "Computer": how much is used, 0 to 1, and the "x free of y" line.
    pub used: Option<f64>,
    pub usage: String,
    /// The file's content type (such as `image/png`) and, when the system has made one, its thumbnail picture.
    pub ctype: String,
    pub thumb: Option<String>,
}

impl Entry {
    pub fn new(name: &str, path: &str, is_dir: bool) -> Self {
        Entry { name: name.into(), path: path.into(), is_dir, size: 0, modified: 0, kind: String::new(), original: None, used: None, usage: String::new(), ctype: String::new(), thumb: None }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SortKey {
    Name,
    Modified,
    Size,
    Kind,
}

/// The items of a folder. Hidden items (names starting with a dot) only when asked for.
pub fn read_dir(dir: &Path, hidden: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let path = item.path();
        // Follow links for what they point at, but a broken link is still listed.
        let meta = fs::metadata(&path).or_else(|_| fs::symlink_metadata(&path));
        let Ok(meta) = meta else { continue };
        let mut e = Entry::new(&name, &path.to_string_lossy(), meta.is_dir());
        e.size = if meta.is_dir() { 0 } else { meta.len() };
        e.modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        out.push(e);
    }
    out
}

/// Names compare the way people read them: "file2" before "file10", capitals and small letters together.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut nx = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    nx.push(c);
                    a.next();
                }
                let mut ny = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    ny.push(c);
                    b.next();
                }
                let (tx, ty) = (nx.trim_start_matches('0'), ny.trim_start_matches('0'));
                let ord = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Folders first, then by the chosen key (ties by name).
pub fn sort(entries: &mut [Entry], key: SortKey, ascending: bool) {
    entries.sort_by(|a, b| {
        let by_name = natural_cmp(&a.name, &b.name);
        let ord = match key {
            SortKey::Name => by_name,
            SortKey::Modified => a.modified.cmp(&b.modified).then(by_name),
            SortKey::Size => a.size.cmp(&b.size).then(by_name),
            SortKey::Kind => natural_cmp(&a.kind, &b.kind).then(by_name),
        };
        // Folders stay on top whichever way the rest goes.
        b.is_dir.cmp(&a.is_dir).then(if ascending { ord } else { ord.reverse() })
    });
}

/// "4.2 MB", "812 KB", "0 bytes": as Finder writes sizes (powers of 1000, like macOS).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return if bytes == 1 { "1 byte".into() } else { format!("{bytes} bytes") };
    }
    let mut v = bytes as f64 / 1000.0;
    let mut u = 0;
    while v >= 1000.0 && u + 1 < UNITS.len() {
        v /= 1000.0;
        u += 1;
    }
    if v >= 100.0 { format!("{:.0} {}", v, UNITS[u]) } else { format!("{:.1} {}", v, UNITS[u]) }
}

/// A name that does not exist yet in `dir`: "untitled folder", "untitled folder 2", ... (`ext` includes the dot).
pub fn unique_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2.. {
        let p = dir.join(format!("{name} {n}{ext}"));
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}

/// Copies a file or a whole folder.
pub fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    if src.is_dir() {
        // Not into itself.
        if dst.starts_with(src) {
            return Err(io::Error::other("a folder cannot be copied into itself"));
        }
        fs::create_dir_all(dst)?;
        for item in fs::read_dir(src)? {
            let item = item?;
            copy_recursive(&item.path(), &dst.join(item.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

/// Splits a name into the part to select when renaming and the extension ("photo.jpg" -> ("photo", ".jpg")).
pub fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

pub fn is_archive(name: &str) -> bool {
    let n = name.to_lowercase();
    [".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.zst", ".7z", ".rar"].iter().any(|e| n.ends_with(e))
}

/// The folder a path sits in, and the pieces of the path for the bar at the bottom.
pub fn breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut acc = PathBuf::new();
    for c in path.components() {
        acc.push(c);
        let label = match c {
            std::path::Component::RootDir => "Computer".to_string(),
            other => other.as_os_str().to_string_lossy().to_string(),
        };
        out.push((label, acc.clone()));
    }
    out
}


// ---------------------------------------------------------------- the Trash (the freedesktop one: files/ and info/)

/// `~/.local/share/Trash`.
pub fn trash_base() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    data.join("Trash")
}

/// "%20" and friends back to characters (the Trash writes paths percent-encoded).
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn info_file(base: &Path, item: &Path) -> PathBuf {
    let name = item.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    base.join("info").join(format!("{name}.trashinfo"))
}

/// What is in the Trash: each item with where it came from and when it was thrown away.
pub fn read_trash(base: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(base.join("files")) else { return out };
    for item in rd.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().to_string();
        let meta = fs::symlink_metadata(&path);
        let is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        let mut e = Entry::new(&name, &path.to_string_lossy(), is_dir);
        if let Ok(m) = &meta {
            e.size = if is_dir { 0 } else { m.len() };
        }
        let info = info_file(base, &path);
        if let Ok(text) = fs::read_to_string(&info) {
            e.original = text.lines().find_map(|l| l.strip_prefix("Path=")).map(percent_decode).map(|p| if Path::new(&p).is_absolute() { p } else { format!("{}/{p}", base.parent().and_then(|d| d.parent()).map(|d| d.to_string_lossy().to_string()).unwrap_or_default()) });
            e.modified = fs::metadata(&info).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        }
        out.push(e);
    }
    out
}

/// Moves an item out of the Trash back to where it was (with a new name if that place is taken).
pub fn restore(base: &Path, item: &Path, original: &str) -> io::Result<PathBuf> {
    let target = Path::new(original);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let target = if target.exists() {
        let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (stem, ext) = split_extension(&name);
        unique_path(target.parent().unwrap_or(Path::new("/")), &format!("{stem} restored"), ext)
    } else {
        target.to_path_buf()
    };
    fs::rename(item, &target).or_else(|_| {
        copy_recursive(item, &target)?;
        if item.is_dir() { fs::remove_dir_all(item) } else { fs::remove_file(item) }
    })?;
    let _ = fs::remove_file(info_file(base, item));
    Ok(target)
}

/// Deletes an item in the Trash for good (and its record).
pub fn forget(base: &Path, item: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(item)?;
    if meta.is_dir() { fs::remove_dir_all(item)? } else { fs::remove_file(item)? }
    let _ = fs::remove_file(info_file(base, item));
    Ok(())
}

/// Files changed lately under `root` (looking a few folders deep, skipping hidden ones), newest first: Finder's Recents.
pub fn recent_files(root: &Path, depth: usize, max: usize, since_secs: i64) -> Vec<Entry> {
    fn walk(dir: &Path, depth: usize, since: i64, out: &mut Vec<Entry>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = item.metadata() else { continue };
            if meta.is_dir() {
                if depth > 0 && !item.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                    walk(&item.path(), depth - 1, since, out);
                }
            } else {
                let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
                if modified >= since {
                    let mut e = Entry::new(&name, &item.path().to_string_lossy(), false);
                    e.size = meta.len();
                    e.modified = modified;
                    out.push(e);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(root, depth, since_secs, &mut out);
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, dir: bool, size: u64, modified: i64) -> Entry {
        let mut x = Entry::new(name, name, dir);
        x.size = size;
        x.modified = modified;
        x
    }

    #[test]
    fn names_are_in_natural_order() {
        let mut v = vec![e("file10", false, 0, 0), e("File2", false, 0, 0), e("file1", false, 0, 0)];
        sort(&mut v, SortKey::Name, true);
        assert_eq!(v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["file1", "File2", "file10"]);
    }

    #[test]
    fn folders_stay_first_even_when_descending() {
        let mut v = vec![e("a.txt", false, 5, 1), e("zdir", true, 0, 0), e("b.txt", false, 9, 2)];
        sort(&mut v, SortKey::Size, false);
        assert_eq!(v[0].name, "zdir");
        assert_eq!(v[1].name, "b.txt");
        sort(&mut v, SortKey::Modified, true);
        assert_eq!(v[1].name, "a.txt");
    }

    #[test]
    fn sizes_read_like_finder() {
        assert_eq!(human_size(0), "0 bytes");
        assert_eq!(human_size(1), "1 byte");
        assert_eq!(human_size(999), "999 bytes");
        assert_eq!(human_size(1500), "1.5 KB");
        assert_eq!(human_size(4_200_000), "4.2 MB");
        assert_eq!(human_size(812_000), "812 KB");
    }

    #[test]
    fn extensions_split_for_renaming() {
        assert_eq!(split_extension("photo.jpg"), ("photo", ".jpg"));
        assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
        assert_eq!(split_extension("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(split_extension("noext"), ("noext", ""));
        assert!(is_archive("A.TAR.GZ") && is_archive("x.zip") && !is_archive("x.txt"));
    }

    #[test]
    fn unique_names_count_up_and_copies_work() {
        let base = std::env::temp_dir().join(format!("pear-finder-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a/b")).unwrap();
        fs::write(base.join("a/b/f.txt"), "hi").unwrap();
        assert_eq!(unique_path(&base, "untitled folder", ""), base.join("untitled folder"));
        fs::create_dir(base.join("untitled folder")).unwrap();
        assert_eq!(unique_path(&base, "untitled folder", ""), base.join("untitled folder 2"));
        copy_recursive(&base.join("a"), &base.join("a copy")).unwrap();
        assert_eq!(fs::read_to_string(base.join("a copy/b/f.txt")).unwrap(), "hi");
        assert!(copy_recursive(&base.join("a"), &base.join("a/inside")).is_err());
        let listed = read_dir(&base, false);
        assert!(listed.iter().any(|x| x.name == "a" && x.is_dir));
        fs::write(base.join(".hidden"), "").unwrap();
        assert!(!read_dir(&base, false).iter().any(|x| x.name == ".hidden"));
        assert!(read_dir(&base, true).iter().any(|x| x.name == ".hidden"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_trash_lists_restores_and_forgets() {
        let base = std::env::temp_dir().join(format!("pear-finder-trash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("files")).unwrap();
        fs::create_dir_all(base.join("info")).unwrap();
        let home = base.join("home/me");
        fs::create_dir_all(&home).unwrap();
        fs::write(base.join("files/note.txt"), "x").unwrap();
        fs::write(base.join("info/note.txt.trashinfo"), format!("[Trash Info]\nPath={}/my%20note.txt\nDeletionDate=2026-01-01T00:00:00\n", home.display())).unwrap();
        let items = read_trash(&base);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original.as_deref(), Some(format!("{}/my note.txt", home.display()).as_str()));
        let back = restore(&base, Path::new(&items[0].path), items[0].original.as_deref().unwrap()).unwrap();
        assert_eq!(back, home.join("my note.txt"));
        assert!(read_trash(&base).is_empty());
        fs::write(base.join("files/gone.txt"), "x").unwrap();
        forget(&base, &base.join("files/gone.txt")).unwrap();
        assert!(!base.join("files/gone.txt").exists());
        assert_eq!(percent_decode("a%20b%2Fc%zz"), "a b/c%zz");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn recents_are_the_newest_files_and_skip_hidden_ones() {
        let base = std::env::temp_dir().join(format!("pear-finder-recent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a/b/c")).unwrap();
        fs::create_dir_all(base.join(".cache")).unwrap();
        fs::write(base.join("new.txt"), "x").unwrap();
        fs::write(base.join("a/inner.txt"), "x").unwrap();
        fs::write(base.join("a/b/c/deep.txt"), "x").unwrap();
        fs::write(base.join(".cache/hidden.txt"), "x").unwrap();
        let found: Vec<String> = recent_files(&base, 2, 10, 0).into_iter().map(|e| e.name).collect();
        assert!(found.contains(&"new.txt".to_string()) && found.contains(&"inner.txt".to_string()));
        assert!(!found.contains(&"hidden.txt".to_string()), "hidden folders are skipped");
        assert!(!found.contains(&"deep.txt".to_string()), "only a couple of levels down");
        assert_eq!(recent_files(&base, 2, 1, 0).len(), 1);
        assert!(recent_files(&base, 2, 10, i64::MAX).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_path_bar_has_a_piece_per_folder() {
        let crumbs = breadcrumbs(Path::new("/home/me/Documents"));
        let labels: Vec<_> = crumbs.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(labels, ["Computer", "home", "me", "Documents"]);
        assert_eq!(crumbs[2].1, PathBuf::from("/home/me"));
    }
}
