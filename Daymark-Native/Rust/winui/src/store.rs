//! The WinUI preview has its own profile. Opening it never migrates a WPF
//! profile, imports an existing account or changes a user's previous installation.
use crate::{
    app::{
        Options,
        backup::{Archive, Previous},
    },
    platform,
};
use daymark_calendar::{
    model::{BACKUP_LIMIT, Check, Document},
    sync::Problem,
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;
use zeroize::Zeroizing;

pub fn read(path: &Path, limit: usize) -> Check<Vec<u8>> {
    let file = File::open(path)
        .map_err(|_| "Couldn’t open the file. Check its location and permissions.")?;
    let mut bytes = vec![];
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Couldn’t read the file.")?;
    if bytes.len() > limit {
        return Err("File exceeds the allowed size.");
    }
    Ok(bytes)
}
/// The temporary file and destination share a directory and volume. The
/// original remains readable until flush and replacement have both succeeded.
pub fn replace(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let temp = path.with_file_name(format!(".daymark-{}.tmp", Uuid::new_v4()));
    let mut f = File::create_new(&temp)?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

mod recovery;

pub const ALREADY_OPEN: &str = "Daymark is already using this calendar. Switch to its open window.";
#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    pub root: PathBuf,
    pub demo: bool,
}
impl Profile {
    pub fn open(demo: bool) -> Check<(Self, File)> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or("Windows local application data is unavailable.")?;
        let root = base
            .join("DaymarkWinUI")
            .join(if demo { "TestCalendar" } else { "Calendar" });
        Self::at(root, demo)
    }
    pub fn at(root: PathBuf, demo: bool) -> Check<(Self, File)> {
        fs::create_dir_all(&root).map_err(|_| "Couldn’t create Daymark’s data folder.")?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("session.lock"))
            .map_err(|_| "Couldn’t lock the Daymark data folder.")?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => ALREADY_OPEN,
            _ => "Couldn’t lock this calendar. Check Daymark’s data folder.",
        })?;
        Ok((Self { root, demo }, lock))
    }
    pub fn get<T: DeserializeOwned + Default>(&self, name: &str) -> Check<T> {
        let file = self.root.join(name);
        if !file
            .try_exists()
            .map_err(|_| "Couldn’t read Daymark settings.")?
        {
            return Ok(T::default());
        }
        serde_json::from_slice(&read(&file, 2_000_000)?)
            .map_err(|_| "The saved settings file is damaged.")
    }
    pub fn put<T: Serialize>(&self, name: &str, value: &T) -> Check<()> {
        let bytes =
            serde_json::to_vec(value).map_err(|_| "Couldn’t prepare the updated settings.")?;
        if bytes.len() > 2_000_000 {
            return Err("Settings exceed the size limit.");
        }
        replace(&self.root.join(name), &bytes)
            .map_err(|_| "Couldn’t save settings. Check permissions and available storage.")
    }
    pub fn export(&self, path: &Path, data: &[u8]) -> Check<()> {
        fn normal(path: &Path) -> Check<String> {
            Ok(path
                .canonicalize()
                .map_err(|_| "Choose an existing export folder.")?
                .to_string_lossy()
                .to_lowercase())
        }
        let parent = normal(path.parent().ok_or("Choose an export folder.")?)?;
        let root = normal(&self.root)?;
        if parent == root
            || parent.starts_with(&format!("{root}\\"))
            || path
                .file_name()
                .is_none_or(|n| n.to_string_lossy().contains(':'))
        {
            return Err("Save the export outside Daymark’s active profile.");
        }
        replace(path, data).map_err(|_| "Couldn’t write your export. Check the destination.")
    }
    pub fn vault(&self) -> PathBuf {
        self.root.join("connections")
    }
    pub fn save_private<T: Serialize>(&self, name: &str, value: &T) -> Result<(), Problem> {
        let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Problem::Storage)?);
        if bytes.len() > 128 * 1024 * 1024 {
            return Err(Problem::Limit);
        }
        let protected = platform::protect(&bytes, true)?;
        fs::create_dir_all(self.vault()).map_err(|_| Problem::Storage)?;
        replace(&self.vault().join(name), &protected).map_err(|_| Problem::Storage)
    }
    pub fn load_private<T: DeserializeOwned>(&self, name: &str) -> Result<T, Problem> {
        let protected =
            read(&self.vault().join(name), 130 * 1024 * 1024).map_err(|_| Problem::Storage)?;
        let bytes = platform::protect(&protected, false)?;
        serde_json::from_slice(&bytes).map_err(|_| Problem::Storage)
    }
    pub fn remove_private(&self, name: &str) -> Result<(), Problem> {
        match fs::remove_file(self.vault().join(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(Problem::Storage),
        }
    }
}
/// Only a profile restore puts layout preferences in history. Calendar edits
/// never reverse unrelated settings, downloads, or account changes.
#[derive(Clone)]
struct Change {
    doc: Arc<Document>,
    layout: Option<Previous>,
}
pub struct Library {
    profile: Profile,
    pub doc: Arc<Document>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl Library {
    pub fn load(profile: &Profile, initial: impl FnOnce() -> Document) -> Check<Arc<Document>> {
        let file = profile.root.join("calendar.json");
        let doc = if file
            .try_exists()
            .map_err(|_| "Couldn’t inspect the calendar file.")?
        {
            Document::from_backup(&read(&file, BACKUP_LIMIT)?)?
        } else {
            if file
                .with_extension("json.bak")
                .try_exists()
                .map_err(|_| "Couldn’t check the backup folder.")?
            {
                return Err(
                    "Your calendar file is missing. A previous save may still be available.",
                );
            }
            let doc = initial();
            if profile.demo {
                replace(&file, &doc.backup()?)
                    .map_err(|_| "Couldn’t create the sample calendar.")?;
            }
            doc
        };
        doc.validate()?;
        Ok(Arc::new(doc))
    }
    pub fn new(profile: &Profile, doc: Arc<Document>) -> Self {
        Self {
            profile: profile.clone(),
            doc,
            undo: vec![],
            redo: vec![],
        }
    }
    fn write(&mut self, next: Arc<Document>) -> Check<()> {
        let bytes = next.backup()?;
        let path = self.profile.root.join("calendar.json");
        let io_error =
            "Couldn’t save. The previous calendar is unchanged. Check available disk space.";
        if path.try_exists().map_err(|_| io_error)? {
            let previous = read(&path, BACKUP_LIMIT)?;
            Document::from_backup(&previous)?;
            replace(&path.with_extension("json.bak"), &previous).map_err(|_| io_error)?;
        }
        replace(&path, &bytes).map_err(|_| io_error)?;
        self.doc = next;
        Ok(())
    }
    pub fn save(&mut self, mut next: Document) -> Check<()> {
        next.upgrade();
        let current = Change {
            doc: Arc::clone(&self.doc),
            layout: None,
        };
        self.write(Arc::new(next))?;
        if self.undo.len() == 20 {
            self.undo.remove(0);
        }
        self.undo.push(current);
        self.redo.clear();
        Ok(())
    }
    // Keep a separate, validated recovery archive, independent of the
    // rotating last-calendar backup and in-session history. Save layout
    // first and roll it back if the calendar cannot be replaced.
    fn write_both(&mut self, doc: Arc<Document>, old: &Options, new: &Options) -> Check<()> {
        let file = self.profile.root.join("windows.json");
        let prior = if file
            .try_exists()
            .map_err(|_| "Couldn’t verify the settings file.")?
        {
            Some(read(&file, 2_000_000)?)
        } else {
            None
        };
        self.profile.put("windows.json", new)?;
        if let Err(error) = self.write(doc) {
            let restored = match prior {
                Some(bytes) => replace(&file, &bytes),
                None => fs::remove_file(&file),
            };
            if restored.is_err() {
                // Retain the old settings in memory. The recovery copy is
                // available even if the storage device went offline.
                let _ = self.profile.put("windows.json", old);
                return Err(
                    "Couldn’t restore settings. Check before-restore.json in the recovery folder.",
                );
            }
            return Err(error);
        }
        Ok(())
    }
    pub fn restore(
        &mut self,
        doc: Document,
        current: &Options,
        restored: &Options,
        full: bool,
    ) -> Check<()> {
        doc.backup()?;
        let snapshot = Archive::encode(&self.doc, current, true)?;
        let folder = self.profile.root.join("recovery");
        let error = "Couldn’t save the recovery copy. No changes were made.";
        fs::create_dir_all(&folder).map_err(|_| error)?;
        replace(&folder.join("before-restore.json"), &snapshot).map_err(|_| error)?;
        let before = Change {
            doc: self.doc.clone(),
            layout: Some(Previous::snapshot(current, &self.doc, full)),
        };
        self.write_both(Arc::new(doc), current, restored)?;
        if self.undo.len() == 20 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        Ok(())
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn history(&mut self, redo: bool, options: &mut Options) -> Check<bool> {
        let next = if redo {
            self.redo.last()
        } else {
            self.undo.last()
        }
        .ok_or("No more changes.")?
        .clone();
        let current = Change {
            doc: self.doc.clone(),
            layout: next
                .layout
                .as_ref()
                .map(|prior| Previous::snapshot(options, &self.doc, prior.full())),
        };
        let changed = next.layout.is_some();
        if let Some(restore) = next.layout {
            let restored = restore.restore(options);
            self.write_both(next.doc, options, &restored)?;
            *options = restored;
        } else {
            self.write(next.doc)?;
        }
        if redo {
            self.redo.pop();
            self.undo.push(current);
        } else {
            self.undo.pop();
            self.redo.push(current);
        }
        Ok(changed)
    }
}
