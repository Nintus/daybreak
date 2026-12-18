use super::dates::{self, Stamp};
use super::*;
use crate::model;

const LIMIT: &str = "Import up to 10,000 calendar records per file and 1,000 changes per series.";
#[derive(Default)]
struct Row {
    props: HashMap<String, (String, String)>,
    except: Vec<(String, String)>,
}
impl Row {
    fn value(&self, key: &str) -> Option<&str> {
        self.props.get(key).map(|(_, v)| v.as_str())
    }
    fn stamp(&self, key: &str) -> Check<Option<Stamp>> {
        self.props
            .get(key)
            .map(|(k, v)| Stamp::parse(k, v))
            .transpose()
    }
    fn cancelled(&self) -> bool {
        self.value("STATUS")
            .is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"))
    }
    fn event(&self, calendar: &str, defaults: Option<&Event>) -> Check<(Event, Stamp)> {
        let start = self.stamp("DTSTART")?.ok_or(BAD)?;
        let end = match (self.stamp("DTEND")?, self.value("DURATION")) {
            (Some(end), None) if end.zone == start.zone && end.all_day == start.all_day => end,
            (None, Some(duration)) => start.after(dates::duration(duration, start)?)?,
            (None, None) if defaults.is_some() => {
                let old = defaults.ok_or(BAD)?;
                let span = match (old.start_utc, old.end_utc) {
                    (Some(first), Some(last)) => last - first,
                    _ => old.end - old.start,
                };
                start.after(span)?
            }
            (None, None) if start.all_day => start.after(Duration::days(1))?,
            _ => return Err(BAD),
        };
        let mut event = Event::new("(Untitled)", start.wall, end.wall, calendar);
        let field = |name: &str, get: fn(&Event) -> &String| {
            self.value(name)
                .map(unescape)
                .or_else(|| defaults.map(get).cloned())
                .unwrap_or_default()
        };
        let title = field("SUMMARY", |e| &e.title);
        if !title.trim().is_empty() {
            event.title = title;
        }
        event.location = field("LOCATION", |e| &e.location);
        event.notes = field("DESCRIPTION", |e| &e.notes);
        event.all_day = start.all_day;
        event.show_as_free = match self.value("TRANSP") {
            Some(s) if s.eq_ignore_ascii_case("TRANSPARENT") => true,
            Some(s) if s.eq_ignore_ascii_case("OPAQUE") => false,
            None => defaults.is_some_and(|e| e.show_as_free),
            _ => return Err(COMPLEX),
        };
        event.recurrence = self
            .value("RRULE")
            .map(|v| dates::rule(v, start))
            .transpose()?;
        event.anchor(start.zone, false, false)?;
        Ok((event, start))
    }
    fn push(&mut self, name: String, key: &str, value: &str) -> Check<()> {
        match name.as_str() {
            "RDATE" | "EXRULE" => return Err(COMPLEX),
            "EXDATE" => {
                if self.except.len() >= 1000 {
                    return Err(LIMIT);
                }
                self.except.push((key.into(), value.into()));
            }
            "UID" | "DTSTART" | "DTEND" | "LOCATION" | "SUMMARY" | "DESCRIPTION" | "TRANSP"
            | "STATUS" | "RRULE" | "RECURRENCE-ID" | "DURATION" => {
                let previous = self.props.insert(name, (key.into(), value.into()));
                if previous.is_some() {
                    return Err(BAD);
                }
            }
            _ => {}
        }
        Ok(())
    }
}
fn group(mut rows: Vec<Row>, calendar: &str, id: Uuid) -> Check<Vec<Event>> {
    let index = rows
        .iter()
        .position(|r| r.value("RECURRENCE-ID").is_none())
        .ok_or(COMPLEX)?;
    let root = rows.remove(index);
    if rows.iter().any(|r| r.value("RECURRENCE-ID").is_none()) {
        return Err(
            "Multiple revisions of the same event were found. Export only the latest version.",
        );
    }
    if root.cancelled() {
        return Ok(vec![]);
    }
    let (mut master, start) = root.event(calendar, None)?;
    master.id = id;
    if (!rows.is_empty() || !root.except.is_empty()) && master.recurrence.is_none() {
        return Err(COMPLEX);
    }
    let mut changes = std::collections::BTreeMap::new();
    let occurrence = |stamp: Stamp| -> Check<Event> {
        let wall = stamp.align(start)?;
        let mut entry = model::occurrence(&master, wall)?;
        // If UTC identifies the later of two local times, the exception
        // cannot be applied silently to the earlier occurrence.
        if entry.start_utc != stamp.instant()? {
            return Err(COMPLEX);
        }
        let hash = Sha256::digest(format!("daymark-ics-change:{id}:{wall}").as_bytes());
        entry.id = Uuid::from_bytes(hash[..16].try_into().unwrap());
        Ok(entry)
    };
    let mut count = 0;
    for (k, v) in &root.except {
        for raw in v.split(',') {
            count += 1;
            if count > 1000 {
                return Err(LIMIT);
            }
            let mut excluded = occurrence(Stamp::parse(k, raw)?)?;
            excluded.is_cancelled = true;
            changes.insert(excluded.start, excluded);
        }
    }
    let mut seen = HashSet::new();
    for row in rows {
        if !row.except.is_empty() || row.value("RRULE").is_some() {
            return Err(COMPLEX);
        }
        let mut original = occurrence(row.stamp("RECURRENCE-ID")?.ok_or(BAD)?)?;
        if !seen.insert(original.start) {
            return Err("A repeating appointment includes duplicate occurrence changes.");
        }
        let original_start = original.start;
        if row.cancelled() {
            original.is_cancelled = true;
        } else {
            let (mut moved, _) = row.event(calendar, Some(&master))?;
            moved.id = original.id;
            moved.series_id = Some(id);
            moved.original_start = Some(original_start);
            original = moved;
        }
        changes.insert(original_start, original);
        if changes.len() > 1000 {
            return Err(LIMIT);
        }
    }
    let mut result = vec![master];
    result.extend(changes.into_values());
    Ok(result)
}
fn parse(data: &[u8], calendar: &str) -> Check<Vec<(Uuid, Vec<Row>)>> {
    if data.len() > BACKUP_LIMIT {
        return Err("Choose an iCalendar file under 20 MB.");
    }
    let raw = std::str::from_utf8(data)
        .map_err(|_| "Choose a UTF-8 iCalendar file.")?
        .trim_start_matches('\u{feff}');
    let mut lines = Vec::<String>::new();
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            lines.last_mut().ok_or(BAD)?.push_str(rest);
        } else if !line.is_empty() {
            lines.push(line.into());
        }
        if lines.len() > 300_000 || lines.last().is_some_and(|s| s.len() > 100_000) {
            return Err("Too many iCalendar lines or an oversized field.");
        }
    }
    let mut stack = vec![];
    let mut row = Row::default();
    let mut groups: Vec<(Uuid, Vec<Row>)> = vec![];
    let mut index = HashMap::<Uuid, usize>::new();
    let mut finished = false;
    let mut records = 0;
    for line in &lines {
        if finished {
            return Err(BAD);
        }
        let (key, value) = line.split_once(':').ok_or(BAD)?;
        let field = key.split(';').next().ok_or(BAD)?.to_ascii_uppercase();
        let section = stack.last().copied();
        match field.as_str() {
            "BEGIN" => {
                match (section, value) {
                    (None, "VCALENDAR")
                    | (Some("VCALENDAR"), "VEVENT")
                    | (Some("VEVENT"), "VALARM")
                    | (Some("VCALENDAR"), "VTIMEZONE")
                    | (Some("VTIMEZONE"), "DAYLIGHT" | "STANDARD") => {}
                    _ => return Err(COMPLEX),
                }
                stack.push(value);
            }
            "END" => {
                if stack.pop() != Some(value) {
                    return Err(BAD);
                }
                if value == "VEVENT" {
                    records += 1;
                    if records > 10_000 {
                        return Err(LIMIT);
                    }
                    let uid = row
                        .value("UID")
                        .filter(|s| !s.trim().is_empty() && s.len() <= 1000)
                        .ok_or("Each imported appointment needs its original UID.")?;
                    let hash = Sha256::digest(
                        format!("daymark-ics:{}:{calendar}{uid}", calendar.len()).as_bytes(),
                    );
                    let id = Uuid::from_bytes(hash[..16].try_into().unwrap());
                    let slot = index.entry(id).or_insert_with(|| {
                        groups.push((id, vec![]));
                        groups.len() - 1
                    });
                    let rows = &mut groups[*slot].1;
                    if rows.len() >= 1001 {
                        return Err(LIMIT);
                    }
                    rows.push(std::mem::take(&mut row));
                }
                finished = value == "VCALENDAR";
            }
            _ if section == Some("VEVENT") => row.push(field, key, value)?,
            _ if section.is_none() => return Err(BAD),
            "METHOD" if !value.eq_ignore_ascii_case("PUBLISH") => {
                return Err("Meeting requests cannot be imported as ordinary events.");
            }
            "VERSION" if section == Some("VCALENDAR") && value != "2.0" => {
                return Err("Use an iCalendar 2.0 export.");
            }
            _ => {}
        }
    }
    if !finished || !stack.is_empty() {
        return Err(BAD);
    }
    Ok(groups)
}
/// A failed parse leaves the destination untouched.
pub fn import(doc: &mut Document, data: &[u8], id: &str) -> Check<usize> {
    let count = append(doc, data, id)?;
    if count == 0 {
        return Err("No new appointments were found. Previously imported UIDs are skipped.");
    }
    Ok(count)
}
/// Like import, but accepts files with only previously imported UIDs so
/// multiple calendars can be staged together for a single review.
pub fn append(doc: &mut Document, data: &[u8], id: &str) -> Check<usize> {
    let existing = doc.events.iter().map(|e| e.id).collect::<HashSet<_>>();
    let mut items = vec![];
    let mut count = 0;
    for (event_id, rows) in parse(data, id)? {
        if existing.contains(&event_id) {
            continue;
        }
        let entries = group(rows, id, event_id)?;
        if entries.is_empty() {
            continue;
        }
        if items.len() + entries.len() > 10_000 {
            return Err(LIMIT);
        }
        items.extend(entries);
        count += 1;
    }
    if count == 0 {
        return Ok(0);
    }
    let mut next = doc.clone();
    next.events.extend(items);
    next.upgrade();
    next.validate()?;
    *doc = next;
    Ok(count)
}
