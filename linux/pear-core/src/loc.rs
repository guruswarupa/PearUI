//! Translation: the same 16 languages as the Windows build, from the same tables (`assets/lang/<code>.tsv`, English text
//! on the left, the translation on the right). English is the default and has no table; text that is not in a
//! table stays English. Programs call `tr` for text they put together themselves; windows are translated as they
//! are shown (see `pear_ui::translate`).

use std::{collections::HashMap, sync::RwLock};

/// Code and name (in that language) of every language that is built in.
pub const LANGUAGES: [(&str, &str); 17] = [
    ("en", "English"),
    ("pt", "Português (Brasil)"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh", "简体中文"),
    ("ru", "Русский"),
    ("hi", "हिन्दी"),
    ("tr", "Türkçe"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("id", "Bahasa Indonesia"),
    ("vi", "Tiếng Việt"),
    ("he", "עברית"),
];

struct State {
    code: String,
    map: HashMap<String, String>,
}

static STATE: RwLock<Option<State>> = RwLock::new(None);

/// The language that matches the desktop's (`LC_ALL`, `LC_MESSAGES`, `LANG`), or "en".
pub fn system_language() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            let two: String = v.chars().take(2).collect::<String>().to_lowercase();
            if LANGUAGES.iter().any(|(c, _)| *c == two) {
                return two;
            }
        }
    }
    "en".into()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads a table. A line is `English<TAB>Translation`, with tabs and new lines inside written as `\t` and `\n`.
pub fn parse_table(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('\t')?;
            Some((unescape(k), unescape(v)))
        })
        .collect()
}

fn load(code: &str) -> HashMap<String, String> {
    if code == "en" {
        return HashMap::new();
    }
    crate::asset(format!("lang/{code}.tsv")).and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_table(&t)).unwrap_or_default()
}

/// Chooses the language: a code, or "System" (anything else too) for the desktop's own.
pub fn set(pref: &str) {
    let code = if LANGUAGES.iter().any(|(c, _)| *c == pref) { pref.to_string() } else { system_language() };
    if STATE.read().ok().and_then(|s| s.as_ref().map(|s| s.code == code)).unwrap_or(false) {
        return;
    }
    let map = load(&code);
    if let Ok(mut s) = STATE.write() {
        *s = Some(State { code, map });
    }
}

/// The language code in use ("en" until `set` is called).
pub fn current() -> String {
    STATE.read().ok().and_then(|s| s.as_ref().map(|s| s.code.clone())).unwrap_or_else(|| "en".into())
}

/// Languages written right to left.
pub fn is_rtl() -> bool {
    current() == "he"
}

fn lookup(s: &str) -> Option<String> {
    let guard = STATE.read().ok()?;
    let state = guard.as_ref()?;
    if state.code == "en" {
        return None;
    }
    if let Some(v) = state.map.get(s) {
        return Some(v.clone());
    }
    // The same text with spaces around it.
    let trimmed = s.trim();
    if !trimmed.is_empty() && trimmed != s {
        if let Some(v) = state.map.get(trimmed) {
            return Some(s.replace(trimmed, v));
        }
    }
    // Text with one number in it ("Switch to window 3"): the table has `{0}` where the number is.
    let bytes = s.as_bytes();
    let start = bytes.iter().position(|b| b.is_ascii_digit())?;
    let end = start + bytes[start..].iter().take_while(|b| b.is_ascii_digit()).count();
    if bytes[end..].iter().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let key = format!("{}{{0}}{}", &s[..start], &s[end..]);
    state.map.get(&key).map(|v| v.replace("{0}", &s[start..end]))
}

/// The text in the chosen language, or the same text when there is no translation.
pub fn tr(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    lookup(s).unwrap_or_else(|| s.to_string())
}

/// Like `format!`, with `{0}`, `{1}`... in a translated pattern.
pub fn tf(pattern: &str, args: &[&str]) -> String {
    let mut out = tr(pattern);
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_read_with_escapes() {
        let t = parse_table("Hello\tBonjour\nLine\\none\tLigne\\nun\nCost {0}\tCoût {0}\n");
        assert_eq!(t["Hello"], "Bonjour");
        assert_eq!(t["Line\none"], "Ligne\nun");
        assert_eq!(t["Cost {0}"], "Coût {0}");
    }

    #[test]
    fn numbers_fill_in_and_missing_text_stays() {
        *STATE.write().unwrap() = Some(State { code: "fr".into(), map: parse_table("Switch to window {0}\tAller à la fenêtre {0}\nOpen\tOuvrir\n") });
        assert_eq!(tr("Open"), "Ouvrir");
        assert_eq!(tr("  Open "), "  Ouvrir ");
        assert_eq!(tr("Switch to window 3"), "Aller à la fenêtre 3");
        assert_eq!(tr("Never heard of it"), "Never heard of it");
        assert_eq!(tf("Open", &[]), "Ouvrir");
        *STATE.write().unwrap() = None;
        assert_eq!(tr("Open"), "Open");
    }
}
