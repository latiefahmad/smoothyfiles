//! Settings › Advanced › Export / Import settings: the settings file made to travel to another PC.
//!
//! Paths of the user's own profile (`C:\Users\me\Downloads`, the pinned folders above all) name a folder only this PC has. The
//! export writes them as `%USERPROFILE%\Downloads`, and the import puts the profile of the PC it runs on back in.

/// Settings that name a program smoothyfiles starts, or a file or folder it loads from wherever the value points: a settings file
/// from someone else must not change them without the user saying so. [`changed_programs`] finds them in a file; the import asks
/// first.
pub const PROGRAM_KEYS: &[&str] = &["ide_path"];

/// What this PC keeps to itself: the history of the folders open and the sessions. Left out of an export (an exported file shared
/// with others carried them), and kept as they are at an import.
pub const PRIVATE_KEYS: &[&str] = &["session_tabs", "session_active", "window"];

/// The keys of [`PROGRAM_KEYS`] whose value in `imported` is another than in `current` (missing counts as empty).
pub fn changed_programs(imported: &toml::Table, current: &toml::Table) -> Vec<&'static str> {
    PROGRAM_KEYS.iter().copied().filter(|k| imported.get(*k).is_some_and(|v| Some(v) != current.get(*k))).collect()
}

const PROFILE_VAR: &str = "%USERPROFILE%";

/// `value` with a leading `profile` (any letter case, followed by the end or a `\`) written as `%USERPROFILE%`.
fn to_portable(value: &str, profile: &str) -> String {
    let p = profile.trim_end_matches('\\');
    if p.is_empty() || value.len() < p.len() || !value.is_char_boundary(p.len()) {
        return value.to_string();
    }
    let (head, rest) = value.split_at(p.len());
    if head.eq_ignore_ascii_case(p) && (rest.is_empty() || rest.starts_with('\\')) {
        format!("{PROFILE_VAR}{rest}")
    } else {
        value.to_string()
    }
}

/// `value` with a leading `%USERPROFILE%` (any letter case) replaced by `profile`.
fn from_portable(value: &str, profile: &str) -> String {
    let n = PROFILE_VAR.len();
    // (the variable as a whole path part: "%USERPROFILE%x" is no profile path)
    if value.len() >= n && value.is_char_boundary(n) && value[..n].eq_ignore_ascii_case(PROFILE_VAR) && (value.len() == n || value[n..].starts_with('\\')) {
        format!("{}{}", profile.trim_end_matches('\\'), &value[n..])
    } else {
        value.to_string()
    }
}

/// Every string in `v`, at any depth, passed through `f`.
fn map_strings(v: &mut toml::Value, f: &dyn Fn(&str) -> String) {
    match v {
        toml::Value::String(s) => *s = f(s),
        toml::Value::Array(a) => a.iter_mut().for_each(|x| map_strings(x, f)),
        toml::Value::Table(t) => t.iter_mut().for_each(|(_, x)| map_strings(x, f)),
        _ => {}
    }
}

/// The text of an exported settings file: the settings with the profile's paths made portable, and this PC's private things left out.
pub fn export_text(settings: &toml::Table, profile: &str) -> Result<String, toml::ser::Error> {
    let mut t = settings.clone();
    for k in PRIVATE_KEYS {
        t.remove(*k);
    }
    let mut v = toml::Value::Table(t);
    map_strings(&mut v, &|s| to_portable(s, profile));
    let toml::Value::Table(t) = v else { unreachable!() };
    toml::to_string_pretty(&t)
}

/// An exported file read back: the settings text with this PC's profile put in, and this PC's private things left out.
pub fn import_text(text: &str, profile: &str) -> Result<String, toml::de::Error> {
    let mut t: toml::Table = toml::from_str(text)?;
    for k in PRIVATE_KEYS {
        t.remove(*k);
    }
    let mut v = toml::Value::Table(t);
    map_strings(&mut v, &|s| from_portable(s, profile));
    Ok(toml::to_string(&v).unwrap_or_default())
}

/// This PC's profile folder (`%USERPROFILE%`), or nothing to replace when it is not set.
pub fn profile() -> String {
    std::env::var("USERPROFILE").unwrap_or_default()
}

/// Puts an imported settings text in place. `take_programs` false keeps this PC's programs ([`PROGRAM_KEYS`]). This PC's window,
/// session and private things always stay.
pub fn apply_import(text: String, take_programs: bool, cx: &mut gpui_kit::App) {
    if let Ok(new) = crate::settings::Settings::parse_lenient_pub(&text) {
        crate::settings::update(cx, |s| {
            let old = s.clone();
            *s = new;
            // this machine's window placement, session and private things
            s.window = old.window;
            s.session_tabs = old.session_tabs.clone();
            s.session_active = old.session_active;
            if !take_programs {
                s.ide_path = old.ide_path.clone();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_and_private_things_neither_leave_nor_arrive() {
        let current: toml::Table = toml::from_str("ide_path = \"\"\n").unwrap();
        let imported: toml::Table = toml::from_str("ide_path = \"\\\\\\\\host\\\\x.exe\"\nshow_hidden = true\n").unwrap();
        assert_eq!(changed_programs(&imported, &current), ["ide_path"]);
        let mut s = toml::Table::new();
        s.insert("session_tabs".into(), toml::Value::Array(vec!["C:\\secret".into()]));
        s.insert("show_hidden".into(), true.into());
        let text = export_text(&s, r"C:\Users\Me").unwrap();
        assert!(!text.contains("secret") && text.contains("show_hidden"));
        let back = import_text("session_tabs = [\"theirs\"]\nshow_hidden = true\n", r"C:\Users\Me").unwrap();
        assert!(!back.contains("theirs"));
        assert_eq!(from_portable("%USERPROFILE%x", r"C:\Users\Me"), "%USERPROFILE%x", "only as a whole path part");
        assert_eq!(from_portable(r"%USERPROFILE%\Docs", r"C:\Users\Me"), r"C:\Users\Me\Docs");
    }

    #[test]
    fn profile_paths_travel_as_the_variable_and_come_back_as_this_pcs() {
        let mut t = toml::Table::new();
        t.insert("pinned".into(), toml::Value::Array(vec![r"C:\Users\Me\Downloads".into()]));
        let text = export_text(&t, r"C:\Users\Me").unwrap();
        assert!(text.contains(r"%USERPROFILE%\Downloads"));
        let back = import_text(&text, r"D:\Users\Other").unwrap();
        assert!(back.contains(r"D:\Users\Other\Downloads"));
    }
}
