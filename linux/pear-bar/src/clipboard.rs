//! The clipboard manager popup, laid out like the Windows one: a search field, All / Text / Links / Images
//! tabs, the history (thumbnails for pictures, Ctrl+1..9 hints), pin and remove buttons on the selected
//! row, and "Clear History (keeps pinned)".
//!
//! Copies are recorded by `pear-clipd` into `pear_core::clipboard`; this only shows them. Choosing an entry puts
//! it back on the clipboard (press Ctrl+V in the app to paste it).

use std::{cell::RefCell, rc::Rc};

use gtk4::{self as gtk, gdk, glib, prelude::*};
use pear_core::clipboard::{self, Entry, Kind, Store};
use pear_ui::g;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    All,
    Text,
    Links,
    Images,
}

struct Item {
    entry: Entry,
    text: String, // empty for pictures
    size: Option<(u32, u32)>,
}

impl Item {
    fn is_link(&self) -> bool {
        self.entry.kind == Kind::Text && clipboard::is_link(&self.text)
    }

    /// The first line, with runs of spaces squeezed, for the row.
    fn title(&self) -> String {
        match (self.entry.kind, self.size) {
            (Kind::Image, Some((w, h))) => format!("Image {w}\u{00D7}{h}"),
            (Kind::Image, None) => "Image".into(),
            _ => self.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }

    fn matches(&self, tab: Tab, query: &str) -> bool {
        let tab_ok = match tab {
            Tab::All => true,
            Tab::Text => self.entry.kind == Kind::Text && !self.is_link(),
            Tab::Links => self.is_link(),
            Tab::Images => self.entry.kind == Kind::Image,
        };
        tab_ok && (query.is_empty() || self.title().to_lowercase().contains(query) || self.text.to_lowercase().contains(query))
    }
}

struct State {
    items: Vec<Item>,
    tab: Tab,
    query: String,
    selected: usize,
    rows: Vec<(gtk::Button, gtk::Box)>, // row and its pin / remove buttons
}

fn load() -> Vec<Item> {
    Store::open()
        .entries()
        .into_iter()
        .map(|entry| {
            let (text, size) = match entry.kind {
                Kind::Text => (clipboard::read_text(&entry), None),
                Kind::Image => (String::new(), clipboard::image_size(&entry.path)),
            };
            Item { entry, text, size }
        })
        .collect()
}

fn have_wl_paste() -> bool {
    std::process::Command::new("wl-paste").arg("--version").output().is_ok()
}

fn flat_button(glyph: char, tip: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("clip-act");
    b.set_focusable(false);
    b.set_tooltip_text(Some(tip));
    b.set_child(Some(&pear_ui::glyph(glyph, 15)));
    b
}

/// The popup's contents. `close` closes the popup window.
pub fn build(close: Rc<dyn Fn()>) -> gtk::Box {
    let st = Rc::new(RefCell::new(State { items: load(), tab: Tab::All, query: String::new(), selected: 0, rows: Vec::new() }));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_width_request(360);

    let search = gtk::SearchEntry::new();
    search.add_css_class("pear-search");
    search.set_placeholder_text(Some("Type to search..."));
    root.append(&search);

    // All | Text | Links | Images
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tabs.add_css_class("clip-tabs");
    tabs.set_homogeneous(true);
    let mut tab_buttons: Vec<(Tab, gtk::Button)> = Vec::new();
    for (tab, label) in [(Tab::All, "All"), (Tab::Text, "Text"), (Tab::Links, "Links"), (Tab::Images, "Images")] {
        let b = gtk::Button::with_label(label);
        b.add_css_class("clip-tab");
        b.set_focusable(false);
        tabs.append(&b);
        tab_buttons.push((tab, b));
    }
    root.append(&tabs);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_propagate_natural_height(true);
    scroller.set_max_content_height(340);
    scroller.set_min_content_height(60);
    root.append(&scroller);

    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let clear = pear_ui::menu_item("Clear History (keeps pinned)", || {});
    root.append(&clear);

    // ---- behaviour -----------------------------------------------------------------------------

    // Which items are shown, as indexes into `items`.
    let visible = {
        let st = st.clone();
        move || -> Vec<usize> {
            let s = st.borrow();
            s.items.iter().enumerate().filter(|(_, it)| it.matches(s.tab, &s.query)).map(|(i, _)| i).collect()
        }
    };

    // Puts an entry back on the clipboard and closes.
    let choose = {
        let (st, close) = (st.clone(), close.clone());
        Rc::new(move |item_index: usize| {
            let s = st.borrow();
            let Some(it) = s.items.get(item_index) else { return };
            if let Some(display) = gdk::Display::default() {
                let cb = display.clipboard();
                match it.entry.kind {
                    Kind::Text => cb.set_text(&it.text),
                    Kind::Image => {
                        if let Ok(tex) = gdk::Texture::from_filename(&it.entry.path) {
                            cb.set_texture(&tex);
                        }
                    }
                }
            }
            drop(s);
            close();
        })
    };

    let select = {
        let (st, scroller, list) = (st.clone(), scroller.clone(), list.clone());
        Rc::new(move |index: usize| {
            let mut s = st.borrow_mut();
            if s.rows.is_empty() {
                return;
            }
            s.selected = index.min(s.rows.len() - 1);
            for (i, (row, actions)) in s.rows.iter().enumerate() {
                if i == s.selected {
                    row.add_css_class("selected");
                } else {
                    row.remove_css_class("selected");
                }
                actions.set_visible(i == s.selected);
            }
            // Keep the selected row in view.
            let row = &s.rows[s.selected].0;
            if let Some(b) = row.compute_bounds(&list) {
                let adj = scroller.vadjustment();
                let (top, bottom) = (b.y() as f64, (b.y() + b.height()) as f64);
                if top < adj.value() {
                    adj.set_value(top);
                } else if bottom > adj.value() + adj.page_size() {
                    adj.set_value(bottom - adj.page_size());
                }
            }
        })
    };

    // Builds the rows for the current tab and search.
    let render: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let render_fn: Rc<dyn Fn()> = {
        let (st, list, visible, choose, select, render_slot) = (st.clone(), list.clone(), visible.clone(), choose.clone(), select.clone(), render.clone());
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            st.borrow_mut().rows.clear();
            let shown = visible();

            if shown.is_empty() {
                let message = if !have_wl_paste() {
                    "Clipboard history needs the wl-clipboard package."
                } else if !pear_core::Config::load().clipboard_history {
                    "Clipboard history is turned off in Settings."
                } else if st.borrow().items.is_empty() {
                    "Nothing copied yet. What you copy appears here."
                } else {
                    "No matches."
                };
                let l = gtk::Label::new(Some(message));
                l.add_css_class("cc-empty");
                l.set_wrap(true);
                l.set_max_width_chars(36);
                l.set_margin_top(18);
                l.set_margin_bottom(18);
                list.append(&l);
                return;
            }

            for (position, &item_index) in shown.iter().enumerate() {
                let (entry, title, is_image, pinned, size) = {
                    let s = st.borrow();
                    let it = &s.items[item_index];
                    (it.entry.clone(), it.title(), it.entry.kind == Kind::Image, it.entry.pinned, it.size)
                };
                let _ = size;

                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                if is_image {
                    let thumb = gtk::Picture::for_filename(&entry.path);
                    thumb.add_css_class("clip-thumb");
                    thumb.set_size_request(40, 40);
                    thumb.set_content_fit(gtk::ContentFit::Cover);
                    thumb.set_can_shrink(true);
                    thumb.set_overflow(gtk::Overflow::Hidden);
                    line.append(&thumb);
                }
                let label = gtk::Label::new(Some(&title));
                label.add_css_class("clip-title");
                label.set_halign(gtk::Align::Start);
                label.set_hexpand(true);
                label.set_xalign(0.0);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(30);
                line.append(&label);

                // Pin and remove show on the selected row; a pinned entry keeps its pin visible.
                let actions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                let pin = flat_button(g::PIN, if pinned { "Unpin" } else { "Pin" });
                let remove = flat_button(g::DISMISS, "Remove");
                actions.append(&pin);
                actions.append(&remove);
                actions.set_visible(false);
                line.append(&actions);

                if position < 9 {
                    let hint = gtk::Label::new(Some(&format!("Ctrl+{}", position + 1)));
                    hint.add_css_class("clip-hint");
                    line.append(&hint);
                }

                let row = gtk::Button::new();
                row.add_css_class("clip-row");
                row.set_focusable(false);
                row.set_child(Some(&line));
                if pinned {
                    row.add_css_class("pinned");
                }

                {
                    let choose = choose.clone();
                    row.connect_clicked(move |_| choose(item_index));
                }
                {
                    let (st, render_slot, id) = (st.clone(), render_slot.clone(), entry.id);
                    pin.connect_clicked(move |_| {
                        let was = st.borrow().items.iter().find(|i| i.entry.id == id).map(|i| i.entry.pinned).unwrap_or(false);
                        Store::open().set_pinned(id, !was);
                        st.borrow_mut().items = load();
                        if let Some(r) = render_slot.borrow().clone() {
                            r();
                        }
                    });
                }
                {
                    let (st, render_slot, id) = (st.clone(), render_slot.clone(), entry.id);
                    remove.connect_clicked(move |_| {
                        Store::open().remove(id);
                        st.borrow_mut().items = load();
                        if let Some(r) = render_slot.borrow().clone() {
                            r();
                        }
                    });
                }
                // Moving over a row selects it.
                let motion = gtk::EventControllerMotion::new();
                {
                    let select = select.clone();
                    motion.connect_enter(move |_, _, _| select(position));
                }
                row.add_controller(motion);

                list.append(&row);
                st.borrow_mut().rows.push((row, actions));
            }
            select(0);
        })
    };
    *render.borrow_mut() = Some(render_fn.clone());

    // Tabs.
    let set_tab_styles = {
        let (st, buttons) = (st.clone(), tab_buttons.clone());
        move || {
            let current = st.borrow().tab;
            for (tab, b) in &buttons {
                if *tab == current {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
        }
    };
    set_tab_styles();
    for (tab, button) in tab_buttons {
        let (st, render, styles) = (st.clone(), render_fn.clone(), set_tab_styles.clone());
        button.connect_clicked(move |_| {
            st.borrow_mut().tab = tab;
            styles();
            render();
        });
    }

    // Search.
    {
        let (st, render) = (st.clone(), render_fn.clone());
        search.connect_search_changed(move |e| {
            st.borrow_mut().query = e.text().to_lowercase();
            render();
        });
    }

    // Clear History.
    {
        let (st, render) = (st.clone(), render_fn.clone());
        clear.connect_clicked(move |_| {
            Store::open().clear_unpinned();
            st.borrow_mut().items = load();
            render();
        });
    }

    // Enter chooses the selected row.
    {
        let (st, visible, choose) = (st.clone(), visible.clone(), choose.clone());
        search.connect_activate(move |_| {
            let selected = st.borrow().selected;
            if let Some(&item_index) = visible().get(selected) {
                choose(item_index);
            }
        });
    }

    // Up / Down move the selection; Ctrl+1..9 choose a row directly.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (st, select, visible, choose) = (st.clone(), select.clone(), visible.clone(), choose.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            let current = st.borrow().selected;
            if mods.contains(gdk::ModifierType::CONTROL_MASK) {
                if let Some(n) = key.to_unicode().and_then(|c| c.to_digit(10)).filter(|d| (1..=9).contains(d)) {
                    if let Some(&item_index) = visible().get(n as usize - 1) {
                        choose(item_index);
                    }
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Down => {
                    select(current + 1);
                    glib::Propagation::Stop
                }
                gdk::Key::Up => {
                    select(current.saturating_sub(1));
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    root.add_controller(keys);

    render_fn();
    search.grab_focus();
    // Keep the closure slot alive with the panel.
    unsafe { root.set_data("pear-clipboard-render", render) };
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn item(kind: Kind, text: &str, size: Option<(u32, u32)>) -> Item {
        Item { entry: Entry { id: 1, kind, pinned: false, path: PathBuf::new() }, text: text.into(), size }
    }

    #[test]
    fn titles_are_the_first_line_squeezed_or_the_picture_size() {
        assert_eq!(item(Kind::Text, "\n  hello    world \nsecond", None).title(), "hello world");
        assert_eq!(item(Kind::Image, "", Some((905, 240))).title(), "Image 905\u{00D7}240");
    }

    #[test]
    fn the_tabs_sort_text_links_and_images() {
        let link = item(Kind::Text, "https://example.com/a", None);
        let text = item(Kind::Text, "just words", None);
        let pic = item(Kind::Image, "", Some((1, 1)));
        assert!(link.matches(Tab::All, "") && text.matches(Tab::All, "") && pic.matches(Tab::All, ""));
        assert!(text.matches(Tab::Text, "") && !link.matches(Tab::Text, "") && !pic.matches(Tab::Text, ""));
        assert!(link.matches(Tab::Links, "") && !text.matches(Tab::Links, ""));
        assert!(pic.matches(Tab::Images, "") && !text.matches(Tab::Images, ""));
    }

    #[test]
    fn search_looks_in_the_whole_copied_text() {
        let long = item(Kind::Text, "first line\nthe needle is here", None);
        assert!(long.matches(Tab::All, "needle"));
        assert!(!long.matches(Tab::All, "absent"));
    }
}
