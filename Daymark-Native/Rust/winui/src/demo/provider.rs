//! Offline responses for the explicitly selected sample profile. This
//! transport cannot contact a service or accept authentication credentials.
use super::monday;
use chrono::{Duration, NaiveDate, TimeZone, Utc};
use daymark_calendar::sync::{Problem, Provider, Request, Response, Result, Transport};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub const SAMPLE: &str = "daymark-offline-sample";
pub struct Sample {
    monday: NaiveDate,
    moved: bool,
    stop: Arc<AtomicBool>,
}

impl Sample {
    pub fn new(moved: bool, stop: Arc<AtomicBool>) -> Self {
        let now = Utc::now().with_timezone(&crate::app::device_zone());
        Self {
            monday: monday(now.date_naive()),
            moved,
            stop,
        }
    }
    fn time(&self, offset: i64, hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        let local = (self.monday + Duration::days(offset))
            .and_hms_opt(hour, minute, 0)
            .unwrap();
        crate::app::device_zone()
            .from_local_datetime(&local)
            .earliest()
            .map(|t| t.to_utc())
            .unwrap_or_else(|| local.and_utc())
    }
    fn google(&self, url: &str) -> Result<Value> {
        if url.contains("/users/me/calendarList?") {
            return Ok(json!({"items":[
                {"id":"alex@example.test","summary":"Alex’s calendar","primary":true,"defaultReminders":[{"method":"popup","minutes":15}]},
                {"id":"community","summary":"Community"}
            ]}));
        }
        if url.contains("/community/events?") {
            return Ok(json!({"nextSyncToken":"community-1","items":[{
                "id":"craft-fair","transparency":"transparent","summary":"Winter market",
                "start":{"date":self.monday+Duration::days(5)},
                "end":{"date":self.monday+Duration::days(6)},"location":"Market square"
            }]}));
        }
        if !url.contains("/alex%40example.test/events?") {
            return Err(Problem::InvalidPage);
        }
        let start = self.time(2, if self.moved { 16 } else { 14 }, 30);
        Ok(json!({"nextSyncToken":"personal-1","items":[{
            "id":"music","reminders":{"useDefault":true},"hangoutLink":"https://meet.google.com/abc-defg-hij","htmlLink":"https://calendar.google.com/calendar/event?eid=sample","summary":"Piano lesson","location":"Room 3",
            "start":{"dateTime":start,"timeZone":crate::app::device_zone().name()},
            "end":{"dateTime":start+Duration::minutes(45)},
            "description":"Sample from Google Calendar. Refresh to see the lesson move by two hours."
        }]}))
    }
    fn microsoft(&self, url: &str) -> Result<Value> {
        if url.contains("/me/calendars?") {
            return Ok(json!({"value":[
                {"id":"office","name":"Studio","isDefaultCalendar":true,"owner":{"address":"casey@example.test"}},
                {"id":"team","name":"Team events","owner":{"address":"casey@example.test"}}
            ]}));
        }
        let (id, title, location, start) = if url.contains("/team/calendarView?") {
            ("offsite", "Team lunch", "Cafe", self.time(4, 12, 0))
        } else if url.contains("/office/calendarView?") || url.contains("/me/calendarView/delta?") {
            (
                "sprint",
                "Sprint planning",
                "Microsoft Teams",
                self.time(2, 10, if self.moved { 15 } else { 0 }),
            )
        } else {
            return Err(Problem::InvalidPage);
        };
        let stamp = |t: chrono::DateTime<Utc>| json!({"dateTime":t.naive_utc(),"timeZone":"UTC"});
        let mut page = json!({"value":[{
            "id":id,"isReminderOn":true,"reminderMinutesBeforeStart":10,"onlineMeeting":{"joinUrl":"https://teams.microsoft.com/l/meetup-join/sample"},"webLink":"https://outlook.office.com/calendar/item/sample","subject":title,"location":{"displayName":location},
            "start":stamp(start),"end":stamp(start+Duration::minutes(45)),
            "originalStartTimeZone":crate::app::device_zone().name(),
            "bodyPreview":"Sample from Microsoft Outlook."
        }]});
        if url.contains("/me/calendarView/delta?") {
            page["@odata.deltaLink"] = json!(
                "https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=studio-1"
            );
        }
        Ok(page)
    }
}
impl Transport for Sample {
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Acquire) {
            Err(Problem::Cancelled)
        } else {
            Ok(())
        }
    }
    fn send(&self, request: Request<'_>) -> Result<Response> {
        self.check()?;
        let Request::Read {
            provider,
            url,
            bearer: SAMPLE,
        } = request
        else {
            return Err(Problem::Unsupported);
        };
        let data = match provider {
            Provider::Google => self.google(url)?,
            Provider::Microsoft => self.microsoft(url)?,
        };
        Ok(Response {
            status: 200,
            body: Zeroizing::new(data.to_string().into_bytes()),
            retry_after: None,
        })
    }
}
