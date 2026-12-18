//! Read-only, explicitly requested import preview. Restrict discovery to known
//! application locations and a handful of classic Outlook profile values.
use crate::{platform::wide, store::read};
use daymark_calendar::{
    migration::Discovery,
    model::{BACKUP_LIMIT, Check},
};
use std::{
    collections::BTreeSet,
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::{Registry::*, WindowsProgramming::DRIVE_FIXED},
};
use zeroize::Zeroizing;

pub fn local(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir) {
        return false;
    }
    let root = format!("{}:\\", letter as char);
    // SAFETY: a terminated drive root, never a network path. Do not probe
    // descendant files until each parent has passed the reparse-point check.
    if unsafe { GetDriveTypeW(wide(&root).as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    let mut file = PathBuf::from(root);
    for component in parts {
        let Component::Normal(name) = component else {
            return false;
        };
        if name.to_string_lossy().contains([':', '\0']) {
            return false;
        }
        file.push(name);
        if !fs::symlink_metadata(&file)
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        {
            return false;
        }
    }
    true
}
pub fn read_calendar(path: &Path) -> Check<Vec<u8>> {
    if !is_calendar(path) || !local(path) {
        return Err("A discovered calendar file moved or is no longer local. Scan again.");
    }
    read(path, BACKUP_LIMIT)
}
fn is_calendar(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("ics"))
}
fn find_calendars(dir: &Path, depth: usize, count: &mut usize, out: &mut Discovery) {
    if depth > 3 || !local(dir) {
        return;
    }
    if *count >= 1000 || out.files.len() >= 100 {
        out.incomplete = true;
        return;
    }
    *count += 1;
    let Ok(items) = fs::read_dir(dir) else {
        out.incomplete = true;
        return;
    };
    for item in items.take(2000).flatten() {
        if out.files.len() >= 100 || *count >= 1000 {
            out.incomplete = true;
            break;
        }
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_file() && is_calendar(&item.path()) {
            out.files.push(item.path());
        } else if kind.is_dir() && depth < 3 {
            let name = item.file_name().to_string_lossy().to_lowercase();
            if [
                "cache",
                "credentials",
                "mail",
                "password",
                "crash",
                "minidump",
                "login",
                "storage",
                "extensions",
                "session",
                "cookies",
                "keychain",
            ]
            .iter()
            .any(|word| name.contains(word))
            {
                continue;
            }
            find_calendars(&item.path(), depth + 1, count, out);
        }
    }
}
fn metadata(file: &Path, limit: usize) -> Option<Zeroizing<Vec<u8>>> {
    if !local(file) {
        return None;
    }
    read(file, limit).ok().map(Zeroizing::new)
}
fn profiles(base: &Path) -> BTreeSet<PathBuf> {
    let mut folders = BTreeSet::new();
    let defaults = base.join("Profiles");
    if local(&defaults)
        && let Ok(entries) = fs::read_dir(defaults)
    {
        for entry in entries.take(50).flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.insert(entry.path());
            }
        }
    }
    if let Some(raw) = metadata(&base.join("profiles.ini"), 200_000)
        && let Ok(ini) = std::str::from_utf8(&raw)
    {
        for section in ini.split('[').filter(|s| s.starts_with("Profile")).take(50) {
            let field = |key: &str| {
                section
                    .lines()
                    .find_map(|l| l.strip_prefix(key))
                    .map(str::trim)
            };
            if let Some(path) = field("Path=") {
                let path = Path::new(path);
                let folder = if field("IsRelative=") == Some("1") && path.is_relative() {
                    base.join(path)
                } else {
                    path.to_owned()
                };
                if local(&folder) && local(&folder.join("prefs.js")) {
                    folders.insert(folder);
                }
            }
        }
    }
    folders
}

fn scan_folders(roaming: &Path) -> Discovery {
    let mut out = Discovery::default();
    let mut visited = 0;
    let fantastical = roaming.join("Fantastical");
    if local(&fantastical) {
        let database = fantastical.join("Database");
        if local(&database)
            && let Ok(items) = fs::read_dir(database)
        {
            let file = items
                .take(500)
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    name.starts_with("sources-") && name.ends_with(".plist") && local(&e.path())
                })
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            if let Some(file) = file {
                if let Some(data) = metadata(&file.path(), 4_000_000) {
                    out.fantastical(&data)
                } else {
                    out.incomplete = true
                }
            }
        }
        let prefs = fantastical.join("gnustep/Fantastical.plist");
        if let Some(bytes) = metadata(&prefs, 4_000_000)
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            out.fantastical_settings(text);
        }
        find_calendars(&fantastical, 0, &mut visited, &mut out);
    }
    let thunderbird = roaming.join("Thunderbird");
    if local(&thunderbird) {
        for folder in profiles(&thunderbird).into_iter().take(50) {
            if let Some(bytes) = metadata(&folder.join("prefs.js"), 4_000_000)
                && let Ok(text) = std::str::from_utf8(&bytes)
            {
                out.thunderbird(text);
            }
            find_calendars(&folder, 0, &mut visited, &mut out);
        }
    }
    out.files
        .retain(|p| local(p) && is_calendar(p) && p.is_file());
    out.files
        .sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    out.files
        .dedup_by(|a, b| a.as_os_str().eq_ignore_ascii_case(b));
    out.files.truncate(100);
    out.durations.sort();
    out.durations.dedup();
    out.durations.truncate(30);
    out.themes.sort();
    out.themes.dedup();
    out
}
pub fn scan() -> Check<Discovery> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or("Windows app data is unavailable.")?;
    if !local(&base) {
        return Err(
            "Automatic discovery needs a local Windows profile. Use an exported .ics file instead.",
        );
    }
    let mut result = scan_folders(&base);
    for version in ["16.0", "15.0"] {
        let path = format!(r"Software\Microsoft\Office\{version}\Outlook\Profiles");
        let Some(profiles) = Key::open(HKEY_CURRENT_USER, &path) else {
            continue;
        };
        for profile in profiles.names(50) {
            let Some(accounts) = Key::open(
                profiles.0,
                &format!(r"{profile}\9375CFF0413111d3B88A00104B2A6676"),
            ) else {
                continue;
            };
            for name in accounts.names(200) {
                if let Some(row) = Key::open(accounts.0, &name) {
                    result.outlook(|field| row.text(field).unwrap_or_default());
                }
            }
        }
    }
    Ok(result)
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: each successful read-only open produces a single owner.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
impl Key {
    fn open(parent: HKEY, name: &str) -> Option<Self> {
        let mut key = null_mut();
        // SAFETY: the parent is live and name is a terminated string.
        if unsafe { RegOpenKeyExW(parent, wide(name).as_ptr(), 0, KEY_READ, &mut key) } == 0 {
            Some(Self(key))
        } else {
            None
        }
    }
    fn names(&self, limit: u32) -> Vec<String> {
        let mut keys = vec![];
        for i in 0..limit {
            let mut name = [0u16; 260];
            let mut size = name.len() as u32;
            // SAFETY: size describes the full UTF-16 name buffer.
            if unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    name.as_mut_ptr(),
                    &mut size,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } != 0
            {
                break;
            }
            if let Ok(name) = String::from_utf16(&name[..size as usize]) {
                keys.push(name);
            }
        }
        keys
    }
    fn text(&self, field: &str) -> Option<String> {
        let mut data = [0u16; 2048];
        let mut size = size_of_val(&data) as u32;
        // SAFETY: request specific identity fields only. Binary strings use
        // little-endian UTF-16. RegGetValueW receives the byte length.
        if unsafe {
            RegGetValueW(
                self.0,
                null(),
                wide(field).as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_BINARY,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        } != 0
            || !size.is_multiple_of(2)
        {
            return None;
        }
        Some(
            String::from_utf16(&data[..size as usize / 2])
                .ok()?
                .trim_matches(['\0', '\u{feff}'])
                .to_owned(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixtures_only_scan_supported_folders_and_never_change_them() {
        let base = std::env::temp_dir().join(format!("daymark-migration-{}", uuid::Uuid::new_v4()));
        let profile = base.join("Thunderbird/Profiles/work");
        let hidden = profile.join("cache");
        fs::create_dir_all(&hidden).unwrap();
        let prefs = r#"user_pref("mail.identity.id1.useremail","reader@example.test");"#;
        fs::write(profile.join("prefs.js"), prefs).unwrap();
        fs::write(hidden.join("skip.ics"), b"ignore").unwrap();
        fs::write(profile.join("schedule.ics"), b"visible").unwrap();
        fs::write(base.join("unrelated.ics"), b"ignore").unwrap();
        let out = scan_folders(&base);
        assert_eq!(out.files, [profile.join("schedule.ics")]);
        assert_eq!(out.people.len(), 1);
        assert_eq!(fs::read_to_string(profile.join("prefs.js")).unwrap(), prefs);
        assert_eq!(read_calendar(&out.files[0]).unwrap(), b"visible");
        assert!(!local(Path::new(r"\\example.invalid\share\file.ics")));
        assert!(!local(&profile.join("../work/prefs.js")));
        fs::remove_dir_all(base).unwrap();
    }
}
