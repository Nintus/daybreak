//! Recovery always requires an explicit choice. Preserve original bytes
//! separately, even if they came from a newer or unsupported calendar version.
use super::*;

impl Library {
    pub fn last_good(profile: &Profile) -> Check<Arc<Document>> {
        let file = profile.root.join("calendar.json.bak");
        let bytes = read(&file, BACKUP_LIMIT)?;
        Document::from_backup(&bytes).map(Arc::new)
    }
    pub fn retry(&mut self) -> Check<()> {
        let file = self.profile.root.join("calendar.json");
        let bytes = read(&file, BACKUP_LIMIT)?;
        self.doc = Arc::new(Document::from_backup(&bytes)?);
        self.undo.clear();
        self.redo.clear();
        Ok(())
    }
    pub fn recover(&mut self, doc: Arc<Document>) -> Check<Option<String>> {
        let bytes = doc.backup()?;
        let target = self.profile.root.join("calendar.json");
        let preserve = "Couldn’t preserve the original file. Check its permissions and available space. No changes were made.";
        let mut archived = None;
        if target.try_exists().map_err(|_| preserve)? {
            let metadata = fs::symlink_metadata(&target).map_err(|_| preserve)?;
            if !metadata.is_file() || metadata.len() > 128 * 1024 * 1024 {
                return Err(preserve);
            }
            if read(&target, BACKUP_LIMIT)
                .and_then(|v| Document::from_backup(&v))
                .is_ok()
            {
                return Err("The original file is readable again. Choose Retry to open it.");
            }
            let name = format!("calendar-preserved-{}.json", Uuid::new_v4().simple());
            let folder = self.profile.root.join("recovery");
            fs::create_dir_all(&folder).map_err(|_| preserve)?;
            let mut source = File::open(&target).map_err(|_| preserve)?;
            let mut backup = File::create_new(folder.join(&name)).map_err(|_| preserve)?;
            if std::io::copy(&mut source, &mut backup).map_err(|_| preserve)? != metadata.len() {
                return Err(preserve);
            }
            backup.sync_all().map_err(|_| preserve)?;
            archived = Some(name);
        }
        replace(&target, &bytes)
            .map_err(|_| "Couldn’t restore the calendar. The original is unchanged.")?;
        self.doc = doc;
        self.undo.clear();
        self.redo.clear();
        Ok(archived)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daymark_calendar::model::Event;
    #[test]
    fn recovery_requires_selection_and_preserves_original_and_backup() {
        let root = std::env::temp_dir().join(format!("daymark-recovery-{}", Uuid::new_v4()));
        let (profile, lock) = Profile::at(root.clone(), false).unwrap();
        let file = root.join("calendar.json");
        let previous = root.join("calendar.json.bak");
        let mut library = Library::new(&profile, Arc::new(Document::default()));
        let mut first = Document::default();
        first.events.push(Event::new(
            "Example",
            "2027-01-01T10:00:00".parse().unwrap(),
            "2027-01-01T11:00:00".parse().unwrap(),
            "personal",
        ));
        library.save(first.clone()).unwrap();
        library.save(Document::default()).unwrap();
        let backup = fs::read(&previous).unwrap();
        fs::write(&file, b"incomplete").unwrap();
        assert!(Library::load(&profile, Document::default).is_err());
        assert!(library.retry().is_err());
        let saved = Library::last_good(&profile).unwrap();
        assert_eq!(*saved, first);
        assert_eq!(fs::read(&file).unwrap(), b"incomplete");
        assert!(library.save(Document::default()).is_err());
        let name = library.recover(saved.clone()).unwrap().unwrap();
        assert_eq!(
            fs::read(root.join("recovery").join(name)).unwrap(),
            b"incomplete"
        );
        assert_eq!(fs::read(&previous).unwrap(), backup);
        assert_eq!(Library::load(&profile, Document::default).unwrap(), saved);
        assert!(library.recover(saved.clone()).is_err());
        fs::remove_file(&file).unwrap();
        assert!(Library::load(&profile, Document::default).is_err());
        assert_eq!(library.recover(saved).unwrap(), None);
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }
}
