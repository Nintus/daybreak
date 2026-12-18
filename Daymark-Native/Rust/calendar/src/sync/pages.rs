use super::*;

/// A single refresh has a shared budget across discovery and every calendar.
struct Pages<'a, T> {
    transport: &'a T,
    provider: Provider,
    bearer: &'a str,
    pages: usize,
    bytes: usize,
}
impl<'a, T: Transport> Pages<'a, T> {
    fn new(transport: &'a T, provider: Provider, bearer: &'a str) -> Self {
        Self {
            transport,
            provider,
            bearer,
            pages: 0,
            bytes: 0,
        }
    }

    fn visit(
        &mut self,
        first: &str,
        mut consume: impl FnMut(&Value) -> Result<()>,
    ) -> Result<Option<String>> {
        let original = first.parse::<Uri>().map_err(|_| Problem::InvalidPage)?;
        let google = self.provider == Provider::Google;
        let mut seen = HashSet::new();
        let mut next = first.to_owned();
        loop {
            self.transport.check()?;
            if next.len() > 16_384
                || self.pages >= 1000
                || !seen.insert(Sha256::digest(next.as_bytes()))
            {
                return Err(Problem::InvalidPage);
            }
            let target = next.parse::<Uri>().map_err(|_| Problem::InvalidPage)?;
            if target.scheme_str() != Some("https")
                || target.authority() != original.authority()
                || target.path() != original.path()
                || next.contains(['#', '\\'])
                || target.query().is_none()
            {
                return Err(Problem::InvalidPage);
            }
            self.pages += 1;
            let reply = self.transport.send(Request::Read {
                provider: self.provider,
                url: &next,
                bearer: self.bearer,
            })?;
            reply.ensure_success()?;
            self.bytes = self.bytes.saturating_add(reply.body.len());
            if self.bytes > MAX_BYTES || reply.body.len() > MAX_PAGE {
                return Err(Problem::Limit);
            }
            let root: Value = serde_json::from_slice(&reply.body).map_err(|_| Problem::Response)?;
            let items = root[if google { "items" } else { "value" }]
                .as_array()
                .ok_or(Problem::Response)?;
            for (idx, item) in items.iter().enumerate() {
                if idx % 128 == 0 {
                    self.transport.check()?;
                }
                consume(item)?;
            }
            let key = if google {
                "nextPageToken"
            } else {
                "@odata.nextLink"
            };
            let final_key = if google {
                "nextSyncToken"
            } else {
                "@odata.deltaLink"
            };
            let Some(continuation) = root.get(key) else {
                self.transport.check()?;
                return root
                    .get(final_key)
                    .map(|v| {
                        v.as_str()
                            .filter(|s| !s.trim().is_empty() && s.len() < 16_384)
                            .map(str::to_owned)
                            .ok_or(Problem::InvalidPage)
                    })
                    .transpose();
            };
            if root.get(final_key).is_some() {
                return Err(Problem::InvalidPage);
            }
            let more = continuation
                .as_str()
                .filter(|c| !c.trim().is_empty() && c.len() < 16_384)
                .ok_or(Problem::InvalidPage)?;
            next = if google {
                format!("{first}&pageToken={}", escape(more))
            } else {
                more.to_owned()
            };
        }
    }

    fn catalog(&mut self) -> Result<Vec<Source>> {
        let mut calendars = vec![];
        let google = self.provider == Provider::Google;
        let mut seen = HashSet::new();
        self.visit(self.provider.list(), |item| {
            if flag(item, "deleted") || flag(item, "hidden") {
                return Ok(());
            }
            let id = required(item, "id")?;
            if id.len() > 2048 || matches!(id, "." | "..") || !seen.insert(id.to_owned()) {
                return Err(Problem::Response);
            }
            if calendars.len() >= 1000 {
                return Err(Problem::Limit);
            }
            let name = if google {
                text(item, "summaryOverride").or_else(|| text(item, "summary"))
            } else {
                text(item, "name")
            };
            let primary = flag(
                item,
                if google {
                    "primary"
                } else {
                    "isDefaultCalendar"
                },
            );
            let owner = if google {
                primary.then_some(id)
            } else {
                text(&item["owner"], "address")
            };
            let color = match (google, primary) {
                (true, true) => "Orange",
                (false, true) => "Teal",
                _ => ["Blue", "Violet", "Rose", "Teal", "Orange"][calendars.len() % 5],
            };
            calendars.push(Source {
                id: id.into(),
                name: clipped(name.unwrap_or("Calendar"), 80),
                primary,
                owner: owner.map(|s| clipped(s, 140)),
                color: color.into(),
                popup_minutes: popup(&item["defaultReminders"]),
            });
            Ok(())
        })?;
        if calendars.iter().filter(|c| c.primary).count() > 1 {
            return Err(Problem::Response);
        }
        calendars.sort_by(|a, b| {
            b.primary
                .cmp(&a.primary)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(calendars)
    }
}

pub fn discover(
    transport: &impl Transport,
    provider: Provider,
    bearer: &str,
) -> Result<Vec<Source>> {
    Pages::new(transport, provider, bearer).catalog()
}

pub struct SyncPlan<'a> {
    pub account: Uuid,
    pub provider: Provider,
    pub label: &'a str,
    pub selected: Option<&'a BTreeSet<String>>,
    pub now: DateTime<Utc>,
}

pub fn snapshot(
    transport: &impl Transport,
    bearer: &str,
    plan: SyncPlan<'_>,
    progress: impl FnMut(usize, usize, &str),
) -> Result<Account> {
    snapshot_checked(transport, bearer, plan, |_| Ok(()), progress)
}

/// Check the signed-in account against its previous primary calendar before
/// following selected calendar IDs or allowing any credential replacement.
pub fn snapshot_checked(
    transport: &impl Transport,
    bearer: &str,
    plan: SyncPlan<'_>,
    check_owner: impl FnOnce(&[Source]) -> Result<()>,
    progress: impl FnMut(usize, usize, &str),
) -> Result<Account> {
    refresh_checked(transport, bearer, plan, None, check_owner, progress)
}

/// Refresh into a new account value. Work against the previous cache only for
/// the same owner, calendar and UTC window. Dropping a failed attempt leaves
/// all previous events, links and sync tokens intact.
pub fn refresh_checked(
    transport: &impl Transport,
    bearer: &str,
    plan: SyncPlan<'_>,
    previous: Option<&Account>,
    check_owner: impl FnOnce(&[Source]) -> Result<()>,
    mut progress: impl FnMut(usize, usize, &str),
) -> Result<Account> {
    let mut pages = Pages::new(transport, plan.provider, bearer);
    let sources = pages.catalog()?;
    check_owner(&sources)?;
    let selected = match plan.selected {
        Some(ids) => ids.clone(),
        None => sources
            .iter()
            .filter(|s| s.primary)
            .take(1)
            .map(|s| s.id.clone())
            .collect(),
    };
    if selected.len() > MAX_SELECTED {
        return Err(Problem::Limit);
    }
    if selected
        .iter()
        .any(|id| !sources.iter().any(|s| s.id == *id))
    {
        return Err(Problem::Selection);
    }
    let midnight = plan
        .now
        .date_naive()
        .and_time(chrono::NaiveTime::MIN)
        .and_utc();
    let start = midnight
        .checked_sub_months(Months::new(3))
        .ok_or(Problem::TimeZone)?;
    let end = midnight
        .checked_add_months(Months::new(15))
        .ok_or(Problem::TimeZone)?;
    let previous = previous.filter(|a| {
        a.id == plan.account
            && a.start == start
            && a.end == end
            && a.same_owner(plan.provider, &sources)
    });
    let mut events = Vec::new();
    let mut updates = UpdateState::default();
    let mut links = HashMap::new();
    for (i, cal) in sources
        .iter()
        .filter(|c| selected.contains(&c.id))
        .enumerate()
    {
        progress(i + 1, selected.len(), &cal.name);
        let batch = Batch {
            account: plan.account,
            cal,
            start,
            end,
            remaining: 100_000 - events.len(),
        };
        // A calendar's default popup can change without any event being
        // updated. Rebuild just this calendar in that case.
        let prior = previous.filter(|p| {
            p.selected.contains(&cal.id)
                && p.updates.cursors.contains_key(&cal.id)
                && p.sources
                    .iter()
                    .any(|source| source.id == cal.id && source.popup_minutes == cal.popup_minutes)
        });
        let result = batch.fetch(&mut pages, prior, false);
        let result = match result {
            Err(Problem::Service(400 | 404 | 410)) if prior.is_some() => {
                batch.fetch(&mut pages, None, false)
            }
            result => result,
        };
        let (download, cursor) = match result {
            // Some Microsoft tenants don't offer change tracking. The ordinary
            // calendarView endpoint still has the same read-only permission.
            Err(Problem::Service(400 | 404 | 405 | 410))
                if plan.provider == Provider::Microsoft && cal.primary =>
            {
                batch.fetch(&mut pages, None, true)?
            }
            result => result?,
        };
        if let Some(cursor) = cursor {
            updates.cursors.insert(cal.id.clone(), cursor);
        }
        for (event, buttons) in download.into_values() {
            if let Some(buttons) = buttons {
                links.insert(event.id, buttons);
            }
            events.push(event);
        }
    }
    pages.transport.check()?;
    events.sort_unstable_by_key(|e| (e.start, e.id));
    let label = if plan.label.trim().is_empty() {
        sources
            .iter()
            .find(|s| s.primary)
            .and_then(|s| s.owner.clone())
            .unwrap_or_else(|| plan.provider.name().into())
    } else {
        clipped(plan.label.trim(), 140)
    };
    Ok(Account {
        id: plan.account,
        provider: plan.provider,
        label,
        selected,
        sources,
        start,
        end,
        refreshed: plan.now,
        events,
        updates,
        links,
    })
}

struct Batch<'a> {
    account: Uuid,
    cal: &'a Source,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    remaining: usize,
}
type Download = HashMap<Uuid, (Event, Option<EventLinks>)>;
const DELTA: &str = "https://graph.microsoft.com/v1.0/me/calendarView/delta";
fn graph_link(s: &str) -> Result<&str> {
    if s.len() > 16_384
        || s.contains(['#', '\\'])
        || !s.starts_with(DELTA)
        || !s.strip_prefix(DELTA).is_some_and(|t| t.starts_with('?'))
    {
        return Err(Problem::InvalidPage);
    }
    let url = s.parse::<Uri>().map_err(|_| Problem::InvalidPage)?;
    if !form_urlencoded::parse(url.query().unwrap_or_default().as_bytes())
        .any(|(k, v)| k.eq_ignore_ascii_case("$deltatoken") && !v.is_empty())
    {
        return Err(Problem::InvalidPage);
    }
    Ok(s)
}
impl Batch<'_> {
    fn fetch(
        &self,
        pages: &mut Pages<'_, impl Transport>,
        prior: Option<&Account>,
        plain: bool,
    ) -> Result<(Download, Option<String>)> {
        let provider = pages.provider;
        let graph_delta = provider == Provider::Microsoft && self.cal.primary && !plain;
        let calendar = &self.cal.id;
        let mut batch = Download::new();
        let first = if let Some(prior) = prior {
            let local = self.cal.local(self.account).id;
            let token = &prior.updates.cursors[calendar];
            for e in prior.events.iter().filter(|e| e.calendar_id == local) {
                batch.insert(e.id, (e.clone(), prior.links.get(&e.id).cloned()));
            }
            if graph_delta {
                graph_link(token)?.to_owned()
            } else if provider == Provider::Google {
                format!(
                    "https://www.googleapis.com/calendar/v3/calendars/{}/events?singleEvents=true&maxResults=1000&syncToken={}",
                    escape(calendar),
                    escape(token)
                )
            } else {
                return Err(Problem::InvalidPage);
            }
        } else if graph_delta {
            let stamp = |t: DateTime<Utc>| escape(&t.to_rfc3339_opts(SecondsFormat::Secs, true));
            format!(
                "{DELTA}?startDateTime={}&endDateTime={}",
                stamp(self.start),
                stamp(self.end)
            )
        } else {
            provider.events(calendar, self.start, self.end)
        };
        let cursor = pages.visit(&first, |item| {
            let id = required(item, "id")?;
            if id.len() > 4096 {
                return Err(Problem::Response);
            }
            let key = identity(self.account, calendar, id);
            if flag(item, "isCancelled")
                || text(item, "status") == Some("cancelled")
                || item.get("@removed").is_some()
            {
                batch.remove(&key);
            } else {
                let entry = map_event(provider, self.account, self.cal, item)?;
                // A changed event can move outside the date bounds. Provider
                // tokens need not repeat the original filter on every request.
                let outside = if let (Some(s), Some(e)) = (entry.start_utc, entry.end_utc) {
                    s >= self.end || (e <= self.start && s < self.start)
                } else {
                    entry.start >= self.end.naive_utc() || entry.end <= self.start.naive_utc()
                };
                if outside {
                    batch.remove(&key);
                } else {
                    batch.insert(key, (entry, EventLinks::from_event(provider, item)));
                }
                if batch.len() > MAX_EVENTS || batch.len() > self.remaining {
                    return Err(Problem::Limit);
                }
            }
            Ok(())
        })?;
        if graph_delta {
            graph_link(cursor.as_deref().ok_or(Problem::InvalidPage)?)?;
        }
        if prior.is_some() && cursor.is_none() {
            return Err(Problem::InvalidPage);
        }
        if batch.len() > self.remaining {
            return Err(Problem::Limit);
        }
        Ok((
            batch,
            if graph_delta || provider == Provider::Google {
                cursor
            } else {
                None
            },
        ))
    }
}
