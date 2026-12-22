//! Folders and order for All Apps, as in the Windows build (AllAppsFolders.cs):
//!  - drop an app on another app to make a folder, or on a folder to add it;
//!  - drop an app on the edge of a tile to put it before or after that tile;
//!  - a folder left with fewer than two apps goes away, and the app returns to the grid.
//!
//! Saved in `~/.config/pear/allapps`, one line per folder and one for the order:
//! ```text
//! folder<TAB>id<TAB>name<TAB>app1.desktop,app2.desktop
//! order<TAB>firefox.desktop<TAB>folder:3<TAB>...
//! ```

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub folders: Vec<Folder>,
    /// The grid order you set: app ids and `folder:<id>` entries. Anything not listed follows, by name.
    pub order: Vec<String>,
}

/// Where a dropped app goes relative to the tile it was dropped on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drop {
    Before,
    Into,
    After,
}

/// The part of a tile (`x` of `width`) decides it: the outer quarters place before/after, the middle goes in.
pub fn drop_zone(x: f64, width: f64) -> Drop {
    let f = x / width.max(1.0);
    if f < 0.25 {
        Drop::Before
    } else if f > 0.75 {
        Drop::After
    } else {
        Drop::Into
    }
}

pub fn folder_key(id: &str) -> String {
    format!("folder:{id}")
}

impl Layout {
    pub fn path() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("pear").join("allapps"))
    }

    pub fn load() -> Layout {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Layout::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, self.to_text()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn parse(text: &str) -> Layout {
        let mut layout = Layout::default();
        for line in text.lines() {
            let mut f = line.split('\t');
            match f.next() {
                Some("folder") => {
                    let (Some(id), Some(name), Some(apps)) = (f.next(), f.next(), f.next()) else { continue };
                    let apps: Vec<String> = apps.split(',').filter(|a| !a.is_empty()).map(str::to_string).collect();
                    layout.folders.push(Folder { id: id.to_string(), name: name.to_string(), apps });
                }
                Some("order") => layout.order = f.filter(|s| !s.is_empty()).map(str::to_string).collect(),
                _ => {}
            }
        }
        layout
    }

    pub fn to_text(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', ','], " ");
        let mut out = String::new();
        for f in &self.folders {
            out.push_str(&format!("folder\t{}\t{}\t{}\n", f.id, clean(&f.name), f.apps.join(",")));
        }
        if !self.order.is_empty() {
            out.push_str(&format!("order\t{}\n", self.order.join("\t")));
        }
        out
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn folder_of(&self, app: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.apps.iter().any(|a| a == app))
    }

    /// Drops uninstalled apps from the folders, and any folder with fewer than two apps. Returns whether anything changed.
    pub fn tidy(&mut self, installed: &[String]) -> bool {
        let before = self.clone();
        for f in &mut self.folders {
            f.apps.retain(|a| installed.contains(a));
        }
        self.folders.retain(|f| f.apps.len() >= 2);
        let ids: Vec<String> = self.folders.iter().map(|f| folder_key(&f.id)).collect();
        self.order.retain(|o| !o.starts_with("folder:") || ids.contains(o));
        *self != before
    }

    fn take_out(&mut self, app: &str) {
        for f in &mut self.folders {
            f.apps.retain(|a| a != app);
        }
    }

    fn next_id(&self) -> String {
        let n = self.folders.iter().filter_map(|f| f.id.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        n.to_string()
    }

    /// The grid, in order: `folder:<id>` for folders and the app ids that are not in one. `apps` is every
    /// installed app as (id, name), already sorted by name.
    pub fn items(&self, apps: &[(String, String)]) -> Vec<String> {
        let in_folder: Vec<&String> = self.folders.iter().filter(|f| f.apps.len() >= 2).flat_map(|f| &f.apps).collect();
        let mut named: Vec<(String, String, bool)> = Vec::new(); // key, sort name, is folder
        for f in self.folders.iter().filter(|f| f.apps.len() >= 2) {
            named.push((folder_key(&f.id), f.name.to_lowercase(), true));
        }
        for (id, name) in apps {
            if !in_folder.contains(&id) {
                named.push((id.clone(), name.to_lowercase(), false));
            }
        }
        let place = |key: &str| self.order.iter().position(|o| o == key).unwrap_or(usize::MAX);
        // Placed items first (in your order), then folders, then apps by name.
        named.sort_by(|a, b| place(&a.0).cmp(&place(&b.0)).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1)));
        named.into_iter().map(|(k, _, _)| k).collect()
    }

    /// An app dropped in the middle of another app: they become a folder (or join the other app's folder).
    pub fn drop_on_app(&mut self, dragged: &str, other: &str, name: &str) {
        if dragged == other {
            return;
        }
        let other_folder = self.folder_of(other).map(|f| f.id.clone());
        self.take_out(dragged);
        match other_folder {
            Some(id) => {
                if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
                    f.apps.push(dragged.to_string());
                }
            }
            None => {
                let id = self.next_id();
                self.folders.push(Folder { id, name: name.to_string(), apps: vec![other.to_string(), dragged.to_string()] });
            }
        }
        self.cleanup_after_move();
    }

    /// An app dropped in the middle of a folder tile.
    pub fn drop_on_folder(&mut self, dragged: &str, folder_id: &str) {
        if self.folder_of(dragged).is_some_and(|f| f.id == folder_id) {
            return;
        }
        self.take_out(dragged);
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == folder_id) {
            f.apps.push(dragged.to_string());
        }
        self.cleanup_after_move();
    }

    /// Takes an app out of its folder (dragged out of the open folder, or the menu).
    pub fn remove_from_folder(&mut self, app: &str) {
        self.take_out(app);
        self.cleanup_after_move();
    }

    /// Puts an app before or after a tile (`target` is an app id or `folder:<id>`), and remembers the whole order.
    /// `current` is the grid as shown now (from [`Layout::items`]).
    pub fn reorder(&mut self, dragged: &str, target: &str, after: bool, current: &[String]) {
        if dragged == target {
            return;
        }
        self.take_out(dragged);
        self.cleanup_after_move();
        let mut list: Vec<String> = current.iter().filter(|k| k.as_str() != dragged).cloned().collect();
        // Folders that dissolved are gone from the list; the dragged app is a loose app now.
        list.retain(|k| !k.starts_with("folder:") || self.folders.iter().any(|f| &folder_key(&f.id) == k));
        let Some(at) = list.iter().position(|k| k == target) else {
            list.push(dragged.to_string());
            self.order = list;
            return;
        };
        list.insert(if after { at + 1 } else { at }, dragged.to_string());
        self.order = list;
    }

    pub fn rename(&mut self, folder_id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == folder_id) {
            f.name = name.to_string();
        }
    }

    /// Removes a folder but keeps its apps (they return to the grid).
    pub fn remove_folder(&mut self, folder_id: &str) {
        self.folders.retain(|f| f.id != folder_id);
        self.order.retain(|o| *o != folder_key(folder_id));
    }

    fn cleanup_after_move(&mut self) {
        self.folders.retain(|f| f.apps.len() >= 2);
        let ids: Vec<String> = self.folders.iter().map(|f| folder_key(&f.id)).collect();
        self.order.retain(|o| !o.starts_with("folder:") || ids.contains(o));
    }
}

/// "Visual Studio Code" + "Visual Studio" -> "Visual"; otherwise "Folder".
pub fn suggest_name(a: &str, b: &str) -> String {
    let (wa, wb) = (a.split(' ').next().unwrap_or(""), b.split(' ').next().unwrap_or(""));
    if wa.eq_ignore_ascii_case(wb) && wa.chars().count() > 1 { wa.to_string() } else { "Folder".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(names: &[&str]) -> Vec<(String, String)> {
        names.iter().map(|n| (format!("{n}.desktop"), n.to_string())).collect()
    }

    fn id(n: &str) -> String {
        format!("{n}.desktop")
    }

    #[test]
    fn a_new_layout_is_apps_by_name() {
        let l = Layout::default();
        assert_eq!(l.items(&apps(&["a", "b", "c"])), vec![id("a"), id("b"), id("c")]);
    }

    #[test]
    fn dropping_an_app_on_another_makes_a_folder_that_takes_their_place() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("c"), "Folder");
        assert_eq!(l.folders.len(), 1);
        assert_eq!(l.folders[0].apps, vec![id("c"), id("a")]);
        // Folders come first; the two apps are not loose any more.
        assert_eq!(l.items(&apps(&["a", "b", "c", "d"])), vec!["folder:1".to_string(), id("b"), id("d")]);
    }

    #[test]
    fn dropping_on_a_folder_or_one_of_its_apps_adds_to_it() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "F");
        l.drop_on_folder(&id("c"), "1");
        assert_eq!(l.folders[0].apps.len(), 3);
        l.drop_on_app(&id("d"), &id("a"), "F");
        assert_eq!(l.folders.len(), 1);
        assert_eq!(l.folders[0].apps.len(), 4);
    }

    #[test]
    fn a_folder_with_one_app_left_dissolves() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "F");
        l.remove_from_folder(&id("a"));
        assert!(l.folders.is_empty());
        assert_eq!(l.items(&apps(&["a", "b"])), vec![id("a"), id("b")]);
    }

    #[test]
    fn moving_an_app_between_folders_can_dissolve_the_first() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "One");
        l.drop_on_app(&id("c"), &id("d"), "Two");
        l.drop_on_folder(&id("a"), "2");
        assert_eq!(l.folders.len(), 1, "One had a single app left, so it went");
        assert_eq!(l.folders[0].name, "Two");
        assert_eq!(l.folders[0].apps.len(), 3);
    }

    #[test]
    fn reordering_places_before_and_after_and_is_remembered() {
        let installed = apps(&["a", "b", "c", "d"]);
        let mut l = Layout::default();
        let now = l.items(&installed);
        l.reorder(&id("d"), &id("a"), false, &now);
        assert_eq!(l.items(&installed), vec![id("d"), id("a"), id("b"), id("c")]);
        let now = l.items(&installed);
        l.reorder(&id("d"), &id("c"), true, &now);
        assert_eq!(l.items(&installed), vec![id("a"), id("b"), id("c"), id("d")]);
    }

    #[test]
    fn dragging_out_of_a_folder_to_a_place_takes_it_out() {
        let installed = apps(&["a", "b", "c", "d"]);
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "F");
        l.drop_on_folder(&id("c"), "1");
        let now = l.items(&installed);
        l.reorder(&id("c"), &id("d"), true, &now);
        assert_eq!(l.folder("1").unwrap().apps.len(), 2);
        let items = l.items(&installed);
        assert_eq!(items.last(), Some(&id("c")));
    }

    #[test]
    fn tidy_drops_uninstalled_apps_and_small_folders() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "F");
        assert!(l.tidy(&[id("a")]));
        assert!(l.folders.is_empty());
        assert!(!l.tidy(&[id("a")]));
    }

    #[test]
    fn it_round_trips_through_text() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "My apps");
        let now = l.items(&apps(&["a", "b", "c"]));
        l.reorder(&id("c"), "folder:1", false, &now);
        assert_eq!(Layout::parse(&l.to_text()), l);
        assert_eq!(Layout::parse("junk\nfolder\t1"), Layout::default());
    }

    #[test]
    fn drop_zones_are_quarters_and_the_middle() {
        assert_eq!(drop_zone(5.0, 100.0), Drop::Before);
        assert_eq!(drop_zone(50.0, 100.0), Drop::Into);
        assert_eq!(drop_zone(90.0, 100.0), Drop::After);
    }

    #[test]
    fn rename_and_remove_folder() {
        let mut l = Layout::default();
        l.drop_on_app(&id("a"), &id("b"), "F");
        l.rename("1", "  Work ");
        assert_eq!(l.folders[0].name, "Work");
        l.rename("1", "   ");
        assert_eq!(l.folders[0].name, "Work");
        l.remove_folder("1");
        assert!(l.folders.is_empty());
    }

    #[test]
    fn folders_are_named_after_a_shared_first_word() {
        assert_eq!(suggest_name("Visual Studio Code", "Visual Studio"), "Visual");
        assert_eq!(suggest_name("Firefox", "Thunar"), "Folder");
    }
}
