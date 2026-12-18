//! Strict, non-executing iCalendar exchange. Unsupported date or recurrence
//! semantics reject the entire import before a local change can be committed.
use crate::model::{BACKUP_LIMIT, Check, Document, Event, Rule};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use chrono_tz::Tz;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const BAD: &str = "This iCalendar file contains an incomplete or invalid appointment.";
const COMPLEX: &str =
    "Unsupported repeat or date rule. Export individual occurrences or use a Daymark backup.";
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(c) = chars.next() {
                out.push(if matches!(c, 'n' | 'N') { '\n' } else { c });
            }
        } else {
            out.push(c);
        }
    }
    out
}
mod dates;
mod import;
pub use import::{append, import};

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace("\r\n", "\\n")
        .replace(['\n', '\r'], "\\n")
}
fn emit(out: &mut String, line: &str) -> Check<()> {
    let mut bytes = 0;
    for c in line.chars() {
        if c.is_control() && c != '\t' {
            return Err("Remove control characters before exporting.");
        }
        if bytes + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            bytes = 1;
        }
        out.push(c);
        bytes += c.len_utf8();
    }
    out.push_str("\r\n");
    if out.len() > BACKUP_LIMIT {
        return Err("This iCalendar export is over 20 MB. Use a Daymark backup.");
    }
    Ok(())
}

/// Export a bounded schedule of concrete occurrences. All time-zone rules
/// and exceptions have already been applied by the calendar engine.
pub fn export(doc: &Document, first: NaiveDate, days: u32, z: Tz) -> Check<String> {
    export_selected(doc, first, days, z, None)
}
pub fn export_selected(
    doc: &Document,
    first: NaiveDate,
    days: u32,
    z: Tz,
    calendar: Option<&str>,
) -> Check<String> {
    let allowed = doc
        .events
        .iter()
        .filter(|e| calendar.is_none_or(|id| id == e.calendar_id));
    let entries = crate::model::visible(allowed, first, days, z, &HashSet::new())?;
    if entries.is_empty() || entries.len() > 10_000 {
        return Err("Choose a period with 1–10,000 local appointments.");
    }
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Daymark//Windows Calendar//EN\r\n",
    );
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    for e in entries {
        emit(&mut out, "BEGIN:VEVENT")?;
        let key = e
            .original_start
            .map(|t| t.format("-%Y%m%dT%H%M%S").to_string())
            .unwrap_or_default();
        emit(
            &mut out,
            &format!("UID:{}{key}@daymark", e.series_id.unwrap_or(e.id)),
        )?;
        emit(&mut out, &format!("DTSTAMP:{stamp}"))?;
        for (name, wall, utc) in [
            ("DTSTART", e.start, e.start_utc),
            ("DTEND", e.end, e.end_utc),
        ] {
            let value = if e.all_day {
                format!(";VALUE=DATE:{}", wall.format("%Y%m%d"))
            } else if let Some(t) = utc {
                format!(":{}", t.format("%Y%m%dT%H%M%SZ"))
            } else {
                format!(":{}", wall.format("%Y%m%dT%H%M%S"))
            };
            emit(&mut out, &format!("{name}{value}"))?;
        }
        for (name, value) in [
            ("SUMMARY", e.title),
            ("LOCATION", e.location),
            ("DESCRIPTION", e.notes),
        ] {
            if !value.is_empty() {
                emit(&mut out, &format!("{name}:{}", escape(&value)))?;
            }
        }
        if e.show_as_free {
            emit(&mut out, "TRANSP:TRANSPARENT")?;
        }
        emit(&mut out, "END:VEVENT")?;
    }
    emit(&mut out, "END:VCALENDAR")?;
    Ok(out)
}
