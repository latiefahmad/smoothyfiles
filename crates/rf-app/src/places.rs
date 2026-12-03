//! Shared sidebar/home data: drives and pinned folders, loaded off the UI thread.

use std::path::PathBuf;

use gpui_kit::assets::IconName as L;
use gpui_kit::*;
use rf_win::{Drive, DriveKind, KnownFolder};

/// Drive display name with the generic fallback labels translated ("Yerel Disk (C:)").
pub fn drive_name(d: &Drive) -> String {
    if d.label.is_empty() {
        let kind = match d.kind {
            DriveKind::Removable => crate::t!("USB Sürücü"),
            DriveKind::Network => crate::t!("Ağ Sürücüsü"),
            DriveKind::Optical => crate::t!("DVD Sürücü"),
            _ => crate::t!("Yerel Disk"),
        };
        format!("{kind} ({}:)", d.letter)
    } else {
        d.display_name()
    }
}

#[derive(Clone)]
pub struct Pinned {
    pub title: String,
    pub path: PathBuf,
    pub icon: L,
}

#[derive(Clone)]
pub struct Recent {
    pub name: String,
    pub target: PathBuf,
    pub used_ms: i64,
    pub is_dir: bool,
}

/// How many recent items Home lists (as many as the Windows app).
const RECENT_SHOWN: usize = 30;

/// Adds `path` to the sidebar's Drives section, or takes it out when it is there (issue 408).
pub fn toggle_drive_place(path: PathBuf, cx: &mut App) {
    crate::settings::update(cx, |s| {
        if let Some(i) = s.drive_places.iter().position(|p| *p == path) {
            s.drive_places.remove(i);
        } else {
            s.drive_places.push(path);
        }
    });
}

/// The recent list of Home: Windows' own recent items, the files that came into Downloads lately, and what smoothyfiles copied onto
/// this PC (issue 421: "show also files you've recently downloaded or copied to the PC, like many Android file managers do"),
/// newest first.
fn load_recent(limit: usize) -> Vec<Recent> {
    let mut all = windows_recent(limit);
    all.extend(recent_downloads(limit));
    all.extend(arrivals());
    merge_recent(all, limit)
}

/// Newest first, each place once (the newest of its times), at most `limit`. Pure.
fn merge_recent(mut all: Vec<Recent>, limit: usize) -> Vec<Recent> {
    all.sort_by(|a, b| b.used_ms.cmp(&a.used_ms));
    let mut out: Vec<Recent> = Vec::with_capacity(limit);
    for r in all {
        if !out.iter().any(|o| o.target == r.target) {
            out.push(r);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// How far back a download or an arrival still counts as recent.
const ARRIVAL_DAYS: i64 = 14;

fn ms_of(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The files that came into Downloads in the last [`ARRIVAL_DAYS`] days (by when they were made there), newest first. A download
/// still being written (.crdownload, .part, .tmp) is left out.
fn recent_downloads(limit: usize) -> Vec<Recent> {
    let Some(dir) = rf_win::known::KnownFolder::Downloads.path() else { return Vec::new() };
    let since = ms_of(std::time::SystemTime::now()) - ARRIVAL_DAYS * 86_400_000;
    let mut out = arrived_in(&dir, since);
    out.sort_by(|a, b| b.used_ms.cmp(&a.used_ms));
    out.truncate(limit);
    out
}

/// How many entries of one folder are looked at, at most (a Downloads folder of thousands of files must not slow Home down).
const DOWNLOADS_LOOKED_AT: usize = 2000;

/// The files made in `dir` since `since` (ms), and in its folders ONE level down whose contents changed since then.
///
/// WHY THE FOLDERS (issue 421, on 1.0.3: "I was sending the files from phone to a folder in C:\Users\User\Downloads\Nectarlink"):
/// many programs put what they receive in a folder of their own inside Downloads (a phone transfer app, Telegram Desktop, a browser
/// set to ask). A folder whose contents changed has a new modification time, so only those are opened, and only one level down.
fn arrived_in(dir: &std::path::Path, since: i64) -> Vec<Recent> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    let mut folders = Vec::new();
    for e in rd.flatten().take(DOWNLOADS_LOOKED_AT) {
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            // (a link or a junction is not followed: it can lead anywhere)
            if !meta.file_type().is_symlink() && meta.modified().is_ok_and(|t| ms_of(t) >= since) {
                folders.push(e.path());
            }
            continue;
        }
        if let Some(r) = arrived_file(&e, &meta, since) {
            out.push(r);
        }
    }
    for folder in folders {
        let Ok(rd) = std::fs::read_dir(&folder) else { continue };
        for e in rd.flatten().take(DOWNLOADS_LOOKED_AT) {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_dir() {
                if let Some(r) = arrived_file(&e, &meta, since) {
                    out.push(r);
                }
            }
        }
    }
    out
}

/// A file of Downloads as a recent item, when it was made there since `since` and is not a download still being written.
fn arrived_file(e: &std::fs::DirEntry, meta: &std::fs::Metadata, since: i64) -> Option<Recent> {
    let name = e.file_name().to_string_lossy().into_owned();
    let ext = name.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "crdownload" | "part" | "tmp" | "partial" | "download") || name.eq_ignore_ascii_case("desktop.ini") {
        return None;
    }
    let at = ms_of(meta.created().or_else(|_| meta.modified()).ok()?);
    (at >= since).then(|| Recent { name, target: e.path(), used_ms: at, is_dir: false })
}

#[cfg(test)]
mod arrived_tests {
    #[test]
    fn files_in_downloads_and_in_its_folders_one_level_down_count_and_deeper_ones_do_not() {
        let root = std::env::temp_dir().join(format!("rf-arrived-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Nectarlink").join("deeper")).unwrap();
        std::fs::write(root.join("a.pdf"), b"x").unwrap();
        std::fs::write(root.join("b.crdownload"), b"x").unwrap();
        std::fs::write(root.join("Nectarlink").join("photo.jpg"), b"x").unwrap();
        std::fs::write(root.join("Nectarlink").join("deeper").join("far.jpg"), b"x").unwrap();
        let mut names: Vec<String> = super::arrived_in(&root, 0).into_iter().map(|r| r.name).collect();
        names.sort();
        assert_eq!(names, ["a.pdf", "photo.jpg"], "a download being written and a file two levels down are not counted");
        // nothing made since a moment in the future
        assert!(super::arrived_in(&root, i64::MAX).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// What smoothyfiles copied onto this PC lately: the items that landed at the top of a copy's destination (`note_arrivals`), kept in
/// `arrivals.json` of the settings folder, at most [`ARRIVALS_KEPT`].
static ARRIVALS: std::sync::Mutex<Option<Vec<(PathBuf, i64)>>> = std::sync::Mutex::new(None);
const ARRIVALS_KEPT: usize = 60;

fn arrivals_file() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("arrivals.json"))
}

fn with_arrivals<T>(f: impl FnOnce(&mut Vec<(PathBuf, i64)>) -> T) -> T {
    let mut g = ARRIVALS.lock().unwrap_or_else(|e| e.into_inner());
    let list = g.get_or_insert_with(|| {
        arrivals_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Vec<(PathBuf, i64)>>(&t).ok()).unwrap_or_default()
    });
    f(list)
}

/// Notes items a copy brought onto this PC (from another drive, a phone, a share), for Home's recent list. Called by the copy when it
/// has finished; the list is written at once (it is a few lines).
pub fn note_arrivals(items: &[PathBuf]) {
    if items.is_empty() {
        return;
    }
    let now = ms_of(std::time::SystemTime::now());
    let text = with_arrivals(|list| {
        list.retain(|(p, _)| !items.contains(p));
        list.extend(items.iter().map(|p| (p.clone(), now)));
        list.sort_by(|a, b| b.1.cmp(&a.1));
        list.truncate(ARRIVALS_KEPT);
        serde_json::to_string(list).ok()
    });
    if let (Some(t), Some(p)) = (text, arrivals_file()) {
        let _ = std::fs::write(p, t);
    }
}

/// The noted arrivals still on the disk and still recent.
fn arrivals() -> Vec<Recent> {
    let since = ms_of(std::time::SystemTime::now()) - ARRIVAL_DAYS * 86_400_000;
    let list = with_arrivals(|l| l.clone());
    list.into_iter()
        .filter(|(_, at)| *at >= since)
        .filter_map(|(p, at)| {
            let meta = std::fs::metadata(&p).ok()?;
            Some(Recent { name: p.file_name()?.to_string_lossy().into_owned(), target: p, used_ms: at, is_dir: meta.is_dir() })
        })
        .collect()
}

/// Windows' own "recent items" (%APPDATA%\Microsoft\Windows\Recent\*.lnk), newest first.
fn windows_recent(limit: usize) -> Vec<Recent> {
    let Some(dir) = dirs::data_dir().map(|d| d.join("Microsoft").join("Windows").join("Recent")) else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut links: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<Recent> = Vec::new();
    for (t, link) in links.into_iter().take(limit * 3) {
        let Ok(info) = rf_win::shortcut::resolve(&link) else { continue };
        if info.target.as_os_str().is_empty() || out.iter().any(|r| r.target == info.target) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&info.target) else { continue };
        out.push(Recent {
            name: info.target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            target: info.target,
            used_ms: t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0),
            is_dir: meta.is_dir(),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Cloud folders (OneDrive, Dropbox, iCloud, Google Drive) and WSL distributions.
fn load_cloud_and_wsl() -> Vec<Pinned> {
    let mut out = Vec::new();
    let mut add = |title: String, path: PathBuf, icon: L| {
        if path.is_dir() && !out.iter().any(|p: &Pinned| p.path == path) {
            out.push(Pinned { title, path, icon });
        }
    };
    for (var, title) in [("OneDriveConsumer", "OneDrive"), ("OneDriveCommercial", "OneDrive (İş)"), ("OneDrive", "OneDrive")] {
        if let Some(v) = std::env::var_os(var) {
            add(title.into(), PathBuf::from(v), L::Cloud);
        }
    }
    if let Some(home) = dirs::home_dir() {
        add("iCloud Drive".into(), home.join("iCloudDrive"), L::Cloud);
        add("Dropbox".into(), home.join("Dropbox"), L::Cloud);
    }
    if let Some(local) = dirs::data_local_dir() {
        // Dropbox records its real location in info.json
        if let Ok(t) = std::fs::read_to_string(local.join("Dropbox").join("info.json")) {
            if let Some(i) = t.find("\"path\": \"") {
                let rest = &t[i + 9..];
                if let Some(j) = rest.find('"') {
                    add("Dropbox".into(), PathBuf::from(rest[..j].replace("\\\\", "\\")), L::Cloud);
                }
            }
        }
    }
    for letter in ['G', 'H'] {
        add("Google Drive".into(), PathBuf::from(format!("{letter}:\\My Drive")), L::Cloud);
    }
    // WSL distributions registered for this user
    if let Ok(lxss) = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Lxss") {
        if let Ok(keys) = lxss.keys() {
            for k in keys {
                if let Ok(d) = lxss.open(&k) {
                    if let Ok(name) = d.get_string("DistributionName") {
                        let path = PathBuf::from(format!(r"\\wsl.localhost\{name}"));
                        out.push(Pinned { title: format!("WSL: {name}"), path, icon: L::SquareTerminal });
                    }
                }
            }
        }
    }
    out
}

pub struct Places {
    pub drives: Vec<Drive>,
    pub cloud: Vec<Pinned>,
    pub pinned: Vec<Pinned>,
    pub recent: Vec<Recent>,
    pub libraries: Vec<rf_win::libraries::Library>,
    /// Network locations ("Add a network location" shortcuts): (name, target).
    pub network: Vec<(String, std::path::PathBuf)>,
    /// Devices under This PC that are not drives (MTP phones, cameras): browsed as shell
    /// folders.
    pub devices: Vec<rf_win::shellfolder::ShellChild>,
    pub loaded: bool,
    _task: Option<Task<()>>,
}

impl Places {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this =
            Self { drives: Vec::new(), cloud: Vec::new(), pinned: Vec::new(), recent: Vec::new(), libraries: Vec::new(), network: Vec::new(), devices: Vec::new(), loaded: false, _task: None };
        this.refresh(cx);
        // Notice drives appearing/disappearing (USB, network mappings) without any shell hooks.
        cx.spawn(async move |this, cx| {
            let mut mask = rf_win::drives::drive_mask();
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                let now = rf_win::drives::drive_mask();
                if now != mask {
                    mask = now;
                    if this.update(cx, |p, cx| p.refresh(cx)).is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
        // Phones come and go without a drive letter: ask the shell now and then. Off the UI
        // thread, and the list is only replaced when it changed. Not while no window is in front
        // of the user (minimised, or another app active): enumerating This PC loads shell
        // extensions and can touch the drives; the look happens again when one comes back.
        cx.spawn(async move |this, cx| loop {
            if !rf_win::window::app_in_front() {
                cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
                if this.upgrade().is_none() {
                    break;
                }
                continue;
            }
            let found = cx.background_spawn(async move { rf_win::shellfolder::devices() }).await;
            let alive = this
                .update(cx, |p, cx| {
                    if p.devices != found {
                        p.devices = found;
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
            cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
        })
        .detach();
        this
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let user_pins = cx.try_global::<crate::settings::Settings>().and_then(|s| s.pinned.clone());
        let work = cx.background_spawn(async move {
            let known = rf_win::known_folders();
            let pinned = match user_pins {
                None => known
                    .into_iter()
                    .map(|(k, path)| Pinned { title: k.title().to_string(), path, icon: known_icon(k) })
                    .collect::<Vec<_>>(),
                Some(paths) => paths
                    .into_iter()
                    .map(|path| match known.iter().find(|(_, p)| *p == path) {
                        Some((k, _)) => Pinned { title: k.title().to_string(), path, icon: known_icon(*k) },
                        None => Pinned {
                            title: rf_core::history::display_name(&path),
                            path,
                            icon: L::Folder,
                        },
                    })
                    .collect(),
            };
            let drives = rf_win::list_drives();
            let recent = load_recent(RECENT_SHOWN);
            let cloud = load_cloud_and_wsl();
            let libraries = rf_win::libraries::list();
            let network = rf_win::network::network_shortcuts();
            (pinned, drives, recent, cloud, libraries, network)
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let (pinned, drives, recent, cloud, libraries, network) = work.await;
            let _ = this.update(cx, |p, cx| {
                // A drive that is gone from the system (unplugged, ejected elsewhere) takes the panes on it Home, as our own eject does
                // (Explorer closes such tabs; going Home keeps the window's tabs as they were). A drive only hidden from the list is
                // still there and is left alone.
                let gone: Vec<char> = p
                    .drives
                    .iter()
                    .map(|d| d.letter)
                    .filter(|l| !drives.iter().any(|d| d.letter == *l) && !rf_win::drives::letter_present(*l))
                    .collect();
                for letter in gone {
                    log::info!("places: {letter}: is gone; panes on it go Home");
                    crate::workspace::release_drive(letter, cx);
                }
                p.pinned = pinned;
                p.drives = drives;
                p.recent = recent;
                p.cloud = cloud;
                p.libraries = libraries;
                p.network = network;
                p.loaded = true;
                cx.notify();
            });
        }));
    }
}

pub fn known_icon(k: KnownFolder) -> L {
    match k {
        KnownFolder::Desktop => L::Monitor,
        KnownFolder::Downloads => L::Download,
        KnownFolder::Documents => L::FileText,
        KnownFolder::Pictures => L::Image,
        KnownFolder::Music => L::Music,
        KnownFolder::Videos => L::Video,
        KnownFolder::Profile => L::House,
    }
}

pub fn drive_icon(d: &Drive) -> L {
    match d.kind {
        DriveKind::Removable => L::Usb,
        DriveKind::Network => L::Network,
        DriveKind::Optical => L::Disc3,
        _ => L::HardDrive,
    }
}

#[cfg(test)]
mod recent_merge_tests {
    use super::{Recent, merge_recent};
    use std::path::PathBuf;

    fn r(p: &str, at: i64) -> Recent {
        Recent { name: p.into(), target: PathBuf::from(p), used_ms: at, is_dir: false }
    }

    /// Issue 421: downloads and copies join Windows' recent items: newest first, each place once, at most the limit.
    #[test]
    fn the_sources_are_merged_newest_first_once_each() {
        let all = vec![r(r"C:\a.txt", 10), r(r"C:\dl\b.zip", 30), r(r"C:\a.txt", 50), r(r"D:\c.jpg", 20)];
        let m = merge_recent(all, 2);
        let names: Vec<&str> = m.iter().map(|x| x.target.to_str().unwrap()).collect();
        assert_eq!(names, [r"C:\a.txt", r"C:\dl\b.zip"]);
        assert_eq!(m[0].used_ms, 50, "a place's newest time");
    }
}
