//! Local profile exchange. The portable layout has explicit fields so a
//! later addition to Options cannot accidentally export account settings.
use super::*;
use daymark_calendar::model::BACKUP_LIMIT;
use serde::Deserialize;

pub const LIMIT: usize = BACKUP_LIMIT + 2_000_000;
const FORMAT: &str = "Daymark.LocalProfile";
const INVALID: &str = "Choose a supported Daymark local profile backup.";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewSettings {
    #[serde(default)]
    month_overview: bool,
    theme: Theme,
    accent: u32,
    custom_dark: bool,
    mode: Mode,
    first_day: u8,
    multi_days: u8,
    zone: String,
    second_zone: String,
    hours: planning::Hours,
    twenty_four: bool,
    hour_height: u32,
    collapsed: bool,
    reduced: bool,
    default_reminder: Option<i32>,
    duration: i64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    sets: Vec<Set>,
    calendar: String,
    show_tasks: bool,
    task_list: Option<String>,
    hidden: HashSet<String>,
    preferences: Option<ViewSettings>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    format: String,
    version: u32,
    created: Instant<Utc>,
    calendar: Document,
    layout: Layout,
}

fn valid_list(list: &Option<String>) -> bool {
    list.as_ref().is_none_or(|s| {
        s.trim() == s && s.encode_utf16().count() <= 64 && !s.chars().any(char::is_control)
    })
}
fn valid_zone(name: &str) -> bool {
    name.is_empty() || daymark_calendar::zone(name).is_some()
}
impl Layout {
    pub(crate) fn capture(o: &Options, doc: &Document, include: bool) -> Self {
        let local = |id: &str| doc.calendars.iter().any(|c| c.id == id);
        let fallback = |id: &str| {
            if local(id) {
                id.to_string()
            } else {
                doc.calendars[0].id.clone()
            }
        };
        let sets = o
            .sets
            .iter()
            .map(|set| {
                let mut set = set.clone();
                set.visible.retain(|id| local(id));
                set.default = fallback(&set.default);
                set
            })
            .collect();
        Self {
            sets,
            calendar: fallback(&o.calendar),
            show_tasks: o.show_tasks,
            task_list: o.task_list.clone(),
            hidden: o.hidden.iter().filter(|id| local(id)).cloned().collect(),
            preferences: include.then(|| ViewSettings {
                month_overview: o.month_overview,
                theme: o.theme,
                accent: o.accent,
                custom_dark: o.custom_dark,
                mode: o.mode,
                first_day: o.first_day,
                multi_days: o.multi_days,
                zone: o.zone.clone(),
                second_zone: o.second_zone.clone(),
                hours: o.hours.clone(),
                twenty_four: o.twenty_four,
                hour_height: o.hour_height,
                collapsed: o.collapsed,
                reduced: o.reduced,
                default_reminder: o.default_reminder,
                duration: o.duration,
            }),
        }
    }
    fn check(&self, doc: &Document) -> Check<()> {
        let local = |id: &String| doc.calendars.iter().any(|c| c.id == *id);
        let mut names = HashSet::new();
        if self.sets.len() > 40
            || !local(&self.calendar)
            || !self.hidden.iter().all(local)
            || !valid_list(&self.task_list)
        {
            return Err(INVALID);
        }
        for set in &self.sets {
            if set.name.trim().is_empty()
                || set.name.chars().count() > 64
                || set.name.chars().any(char::is_control)
                || !names.insert(set.name.trim().to_lowercase())
                || !local(&set.default)
                || !set.visible.iter().all(local)
                || !valid_list(&set.task_list)
            {
                return Err(INVALID);
            }
        }
        if let Some(v) = &self.preferences {
            if v.accent > 0xffffff
                || v.first_day > 6
                || !(2..=7).contains(&v.multi_days)
                || !(40..=100).contains(&v.hour_height)
                || !(5..=1440).contains(&v.duration)
                || v.default_reminder
                    .is_some_and(|m| !(0..=10_080).contains(&m))
                || !valid_zone(&v.zone)
                || !valid_zone(&v.second_zone)
                || v.hours.from.len() > 32
                || v.hours.until.len() > 32
            {
                return Err(INVALID);
            }
            planning::work_range(&v.hours)?;
        }
        Ok(())
    }
    pub(crate) fn apply_to(&self, current: &Options) -> Options {
        let mut o = current.clone();
        o.calendar = self.calendar.clone();
        o.show_tasks = self.show_tasks;
        o.task_list.clone_from(&self.task_list);
        o.hidden.retain(|id| id.starts_with("remote-"));
        o.hidden.extend(self.hidden.iter().cloned());
        o.sets.clone_from(&self.sets);
        o.active = None;
        if let Some(v) = &self.preferences {
            o.month_overview = v.month_overview;
            o.theme = v.theme;
            o.accent = v.accent;
            o.custom_dark = v.custom_dark;
            o.mode = v.mode;
            o.first_day = v.first_day;
            o.multi_days = v.multi_days;
            o.zone.clone_from(&v.zone);
            o.second_zone.clone_from(&v.second_zone);
            o.hours = v.hours.clone();
            o.twenty_four = v.twenty_four;
            o.hour_height = v.hour_height;
            o.collapsed = v.collapsed;
            o.reduced = v.reduced;
            o.default_reminder = v.default_reminder;
            o.duration = v.duration;
        }
        o
    }
}
/// Session history can remember the original sets on this PC, including
/// their opaque calendar references. They never enter a portable archive.
#[derive(Clone)]
pub(crate) struct Previous {
    layout: Layout,
    active: Option<usize>,
}
impl Previous {
    pub fn snapshot(o: &Options, doc: &Document, full: bool) -> Self {
        let mut layout = Layout::capture(o, doc, full);
        layout.sets.clone_from(&o.sets);
        Self {
            layout,
            active: o.active,
        }
    }
    pub fn restore(&self, current: &Options) -> Options {
        Options {
            active: self.active,
            ..self.layout.apply_to(current)
        }
    }
    pub fn full(&self) -> bool {
        self.layout.preferences.is_some()
    }
}
impl Archive {
    pub fn encode(doc: &Document, options: &Options, preferences: bool) -> Check<Vec<u8>> {
        doc.validate()?;
        let mut calendar = doc.clone();
        calendar.upgrade();
        let layout = Layout::capture(options, &calendar, preferences);
        layout.check(&calendar)?;
        let archive = Self {
            format: FORMAT.to_string(),
            version: 1,
            created: Utc::now(),
            calendar,
            layout,
        };
        let bytes =
            serde_json::to_vec(&archive).map_err(|_| "Couldn’t prepare the local profile.")?;
        if bytes.len() > LIMIT {
            return Err("The local profile backup exceeds 22 MB.");
        }
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> Check<Self> {
        if bytes.len() > LIMIT {
            return Err("Choose a local profile under 22 MB.");
        }
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        let archive: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if archive.format != FORMAT || archive.version != 1 {
            return Err(INVALID);
        }
        let mut doc = archive.calendar;
        doc.validate()?;
        let version = doc.version;
        doc.upgrade();
        if version != doc.version {
            return Err(INVALID);
        }
        doc.backup()?;
        archive.layout.check(&doc)?;
        Ok(Self {
            calendar: doc,
            ..archive
        })
    }
    pub fn into_document(self) -> Document {
        self.calendar
    }
    pub fn review(&self, app: &Daymark) -> String {
        let doc = &self.calendar;
        let options = if self.layout.preferences.is_some() {
            "This includes appearance, time zones, work hours and new event defaults."
        } else {
            "Your appearance, time zones, work hours and new event defaults will stay as they are."
        };
        format!(
            "Saved {}. Replace {} local calendars, {} event records, {} tasks and {} calendar sets with {} calendars, {} event records, {} tasks and {} sets.\n\n{options}\n\nAccounts, downloads, sync, notification switches and close behavior stay on this PC. Imported sets contain local calendars only. Daymark saves a recovery copy before replacing your local data.",
            self.created
                .with_timezone(&app.display)
                .format("%b %-d, %Y at %H:%M"),
            app.library.doc.calendars.len(),
            app.library.doc.events.len(),
            app.library.doc.tasks.len(),
            app.options.sets.len(),
            doc.calendars.len(),
            doc.events.len(),
            doc.tasks.len(),
            self.layout.sets.len()
        )
    }
    pub fn apply(&self, library: &mut Library, current: &mut Options) -> Check<()> {
        let restored = self.layout.apply_to(current);
        library.restore(
            self.calendar.clone(),
            current,
            &restored,
            self.layout.preferences.is_some(),
        )?;
        *current = restored;
        Ok(())
    }
}

impl Daymark {
    pub(super) fn after_layout(&mut self) {
        self.display = daymark_calendar::zone(&self.options.zone).unwrap_or_else(device_zone);
        self.zone_input.clone_from(&self.options.zone);
        self.secondary_input.clone_from(&self.options.second_zone);
        self.now = Utc::now().with_timezone(&self.display);
        self.mode = self.options.mode;
        self.tasks = Default::default();
        self.plan = Default::default();
        self.show_date(self.date);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    struct Fixture {
        root: PathBuf,
        lock: Option<fs::File>,
        profile: Profile,
    }
    impl Fixture {
        fn open() -> Self {
            let root = std::env::temp_dir().join(format!("daymark-archive-{}", Uuid::new_v4()));
            let (profile, lock) = Profile::at(root.clone(), false).unwrap();
            Self {
                root,
                profile,
                lock: Some(lock),
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            self.lock.take();
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn example() -> (Document, Options) {
        let document = demo::calendar("2026-12-15".parse().unwrap());
        let set = Set {
            name: "Studio".into(),
            visible: HashSet::from(["work".into(), "remote-secret-id".into()]),
            default: "work".into(),
            show_tasks: true,
            task_list: Some("Production".into()),
        };
        let o = Options {
            month_overview: true,
            theme: Theme::Oled,
            zone: "Europe/London".into(),
            first_day: 6,
            hidden: HashSet::from(["personal".into(), "remote-private-calendar".into()]),
            reminder_calendars: HashSet::from(["remote-appointment-alerts".into()]),
            close: CloseMode::Tray,
            mode: Mode::WorkWeek,
            sets: vec![set],
            sync: true,
            metered: true,
            reminders: true,
            ..Default::default()
        };
        (document, o)
    }
    #[test]
    fn archive_round_trip_excludes_accounts_and_machine_preferences() {
        let (doc, options) = example();
        for full in [true, false] {
            let bytes = Archive::encode(&doc, &options, full).unwrap();
            let text = std::str::from_utf8(&bytes).unwrap();
            for removed in [
                "remote-",
                "reminder_calendars",
                "metered",
                "sync",
                "close",
                "Tray",
            ] {
                assert!(!text.contains(removed))
            }
            let preview = Archive::decode(&bytes).unwrap();
            assert_eq!(preview.calendar, doc);
            assert_eq!(
                preview.layout.sets[0].visible,
                HashSet::from(["work".into()])
            );
            assert_eq!(preview.layout.preferences.is_some(), full);
            assert_eq!(text.contains("Europe/London"), full);
            let folder = Fixture::open();
            let mut library = Library::new(&folder.profile, Arc::new(Document::default()));
            let mut current = Options {
                hidden: HashSet::from(["remote-stays".into()]),
                sync: false,
                reminders: false,
                reminder_calendars: HashSet::from(["remote-allowed".into()]),
                ..Default::default()
            };
            assert!(!folder.root.join("calendar.json").is_file());
            preview.apply(&mut library, &mut current).unwrap();
            assert_eq!(*library.doc, doc);
            assert_eq!(
                Library::load(&folder.profile, Document::default).unwrap(),
                library.doc
            );
            assert_eq!(current.theme, if full { Theme::Oled } else { Theme::Paper });
            assert_eq!(current.month_overview, full);
            assert_eq!(current.close, CloseMode::Ask);
            assert_eq!(
                current.reminder_calendars,
                HashSet::from(["remote-allowed".into()])
            );
            assert!(!current.sync && !current.metered && !current.reminders);
            assert!(current.hidden.contains("remote-stays") && current.hidden.contains("personal"));
            let persisted: Options = folder.profile.get("windows.json").unwrap();
            assert!(persisted.sets == current.sets && persisted.theme == current.theme);
            assert!(!folder.profile.vault().exists());
        }
    }
    #[test]
    fn replacing_a_profile_can_be_undone_and_redone_without_changing_sync() {
        let folder = Fixture::open();
        let (doc, mut current) = example();
        let mut library = Library::new(&folder.profile, Arc::new(Document::default()));
        library.save(doc.clone()).unwrap();
        current.active = Some(0);
        folder.profile.put("windows.json", &current).unwrap();
        let next = Document::default();
        let bytes = Archive::encode(&next, &Options::default(), true).unwrap();
        let review = Archive::decode(&bytes).unwrap();
        assert_eq!(*library.doc, doc);
        review.apply(&mut library, &mut current).unwrap();
        assert!(current.sets.is_empty());
        assert_eq!(current.theme, Theme::Paper);
        assert_eq!(*library.doc, next);
        let previous = fs::read(folder.root.join("recovery/before-restore.json")).unwrap();
        assert_eq!(Archive::decode(&previous).unwrap().calendar, doc);
        assert_eq!(*Library::last_good(&folder.profile).unwrap(), doc);
        current.sync = false;
        assert!(library.history(false, &mut current).unwrap());
        assert_eq!(current.theme, Theme::Oled);
        assert_eq!(current.active, Some(0));
        assert!(current.sets[0].visible.contains("remote-secret-id"));
        assert_eq!(*library.doc, doc);
        assert!(!current.sync);
        assert!(library.history(true, &mut current).unwrap());
        assert_eq!(*library.doc, next);
        assert_eq!(current.theme, Theme::Paper);
        assert!(!current.sync);
    }
    #[test]
    fn failed_calendar_save_rolls_back_preferences_and_history() {
        let folder = Fixture::open();
        let (doc, options) = example();
        let mut current = Options::default();
        let mut library = Library::new(&folder.profile, Arc::new(Document::default()));
        library.save(Document::default()).unwrap();
        folder.profile.put("windows.json", &current).unwrap();
        let bytes = Archive::encode(&doc, &options, true).unwrap();
        let before = fs::read(folder.root.join("windows.json")).unwrap();
        let original = fs::read(folder.root.join("calendar.json")).unwrap();
        fs::create_dir(folder.root.join("calendar.json.bak")).unwrap();
        assert!(
            Archive::decode(&bytes)
                .unwrap()
                .apply(&mut library, &mut current)
                .is_err()
        );
        assert_eq!(fs::read(folder.root.join("windows.json")).unwrap(), before);
        assert_eq!(
            fs::read(folder.root.join("calendar.json")).unwrap(),
            original
        );
        assert_eq!(current.theme, Theme::Paper);
        assert!(library.doc.events.is_empty() && !library.can_redo());
    }
    #[test]
    fn reject_damaged_profiles_before_showing_a_restore_action() {
        let (doc, options) = example();
        let bytes = Archive::encode(&doc, &options, true).unwrap();
        for (field, value) in [
            ("/version", serde_json::json!(99)),
            ("/calendar/Version", serde_json::json!(1)),
            ("/layout/preferences/first_day", serde_json::json!(7)),
            ("/layout/preferences/zone", serde_json::json!("Not a zone")),
            (
                "/layout/sets/0/visible",
                serde_json::json!(["remote-never"]),
            ),
            ("/layout/calendar", serde_json::json!("nonexistent")),
            ("/layout/preferences/hours/from", serde_json::json!("25:00")),
        ] {
            let mut altered: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            *altered.pointer_mut(field).unwrap() = value;
            assert!(
                Archive::decode(&serde_json::to_vec(&altered).unwrap()).is_err(),
                "{field}"
            );
        }
        assert!(Archive::decode(&doc.backup().unwrap()).is_err());
        assert!(Document::from_backup(&bytes).is_err());
        assert!(Archive::decode(&bytes[..bytes.len() - 4]).is_err());
    }
}
