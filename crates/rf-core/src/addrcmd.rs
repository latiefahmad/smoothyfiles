//! What the address bar does with what is typed in it.

/// A typed Windows path the way Explorer writes it: `e:/work//notes` becomes `E:\work\notes`, `//nas/media` becomes `\\nas\media`.
/// Only a path with a drive letter or a `\\server` start is touched; anything else (a relative name, `ftp://…`, `shell:…`, an alias)
/// comes back as it was. Nothing is read from the disk.
pub fn tidy_typed_path(s: &str) -> String {
    let b = s.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && !s[2..].starts_with("//");
    let unc = (s.starts_with(r"\\") || s.starts_with("//")) && !s.contains("://");
    if !drive && !unc {
        return s.to_string();
    }
    let flipped = s.replace('/', r"\");
    // separators run together become one, except the two that start a `\\server` path
    let (head, rest) = if unc { (r"\\", &flipped[2..]) } else { ("", flipped.as_str()) };
    let mut out = String::with_capacity(s.len());
    out.push_str(head);
    let mut last_sep = unc;
    for c in rest.chars() {
        if c == '\\' {
            if last_sep {
                continue;
            }
            last_sep = true;
        } else {
            last_sep = false;
        }
        out.push(c);
    }
    if drive {
        out.replace_range(0..1, &out[0..1].to_ascii_uppercase());
    }
    out
}

#[cfg(test)]
mod tidy_tests {
    use super::tidy_typed_path as t;

    #[test]
    fn a_drive_path_is_written_as_explorer_writes_it() {
        assert_eq!(t("e:/"), r"E:\");
        assert_eq!(t("e:"), "E:");
        assert_eq!(t("e:/work//notes/"), r"E:\work\notes\");
        assert_eq!(t(r"c:\Users\me"), r"C:\Users\me");
        assert_eq!(t(r"C:\Users\\me"), r"C:\Users\me");
    }

    #[test]
    fn a_server_path_keeps_its_two_leading_backslashes() {
        assert_eq!(t("//nas/media/films"), r"\\nas\media\films");
        assert_eq!(t(r"\\nas\\media"), r"\\nas\media");
        assert_eq!(t(r"\\?\C:\long"), r"\\?\C:\long");
    }

    #[test]
    fn anything_else_is_left_alone() {
        for s in ["ftp://host/dir", "shell:Downloads", "notes", r"work\notes", "@docs/sub", "http://x.y/z", "c://odd"] {
            assert_eq!(t(s), s, "{s}");
        }
    }
}
