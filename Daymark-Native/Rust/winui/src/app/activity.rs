//! Build a frozen preview from counts, enums and build metadata. Never copy
//! UI text, error bodies, account labels, URLs, IDs or paths into this file.
use super::*;
use daymark_calendar::sync::{Changes, Failure, refresh_due};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Connect,
    Reconnect,
    Discover,
    Select,
    Refresh,
}

impl Operation {
    pub fn for_action(action: &Action) -> Self {
        match action {
            Action::Connect(_) | Action::SignIn(..) => Self::Connect,
            Action::Reconnect(_) => Self::Reconnect,
            Action::Discover(_) => Self::Discover,
            Action::Refresh(account, selected) if *selected != account.selected => Self::Select,
            Action::Refresh(..) => Self::Refresh,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Connect => "Connect",
            Self::Reconnect => "Reconnect",
            Self::Discover => "List calendars",
            Self::Select => "Update selection",
            Self::Refresh => "Refresh",
        }
    }
}

#[derive(Clone)]
pub struct Attempt {
    pub provider: Provider,
    pub operation: Operation,
    pub manual: bool,
    pub duration: Duration,
    pub problem: Option<Problem>,
}

impl Attempt {
    pub fn summary(&self) -> String {
        let mode = if self.manual { "Manual" } else { "Automatic" };
        let outcome = self.problem.as_ref().map_or("Completed", category);
        format!(
            "{} · {mode} · {} · {outcome} · {} ms",
            self.provider.name(),
            self.operation.label(),
            self.duration.as_millis()
        )
    }
}

fn category(problem: &Problem) -> &'static str {
    match problem {
        Problem::Network => "Network unavailable",
        Problem::Timeout => "Timeout",
        Problem::Cancelled => "Cancelled",
        Problem::Registration => "Check registration",
        Problem::Browser => "Browser unavailable",
        Problem::Declined => "Consent declined",
        Problem::SignIn => "Sign-in needed",
        Problem::Permission => "Permission denied",
        Problem::Response => "Unexpected response",
        Problem::InvalidPage => "Invalid continuation",
        Problem::TimeZone => "Unsupported time",
        Problem::Storage => "Local storage",
        Problem::Limit => "Download limit",
        Problem::Selection => "Review calendar selection",
        Problem::WrongAccount => "Different account",
        Problem::Duplicate => "Already connected",
        Problem::Busy(_) => "Provider pause",
        Problem::Service(_) => "Provider error",
        Problem::Unsupported => "Unsupported operation",
    }
}

fn revision() -> &'static str {
    option_env!("DAYMARK_COMMIT")
        .filter(|s| (7..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(|s| &s[..s.len().min(12)])
        .unwrap_or("local build")
}

fn account_summary(
    account: &Account,
    index: usize,
    issue: Option<&Failure>,
    changes: Option<Changes>,
    now: Instant<Utc>,
    automatic: bool,
    activity: &Activity,
) -> String {
    let age = (now - account.refreshed).num_minutes().max(0);
    let mut lines = format!(
        "Connection {} · {} · {} calendars · {} appointments\nLast successful download {age} minutes ago",
        index + 1,
        account.provider.name(),
        account.selected.len(),
        account.events.len()
    );
    if let Some(changes) = changes {
        let _ = write!(lines, "\nLast download · {}", changes.summary());
    }
    if let Some(issue) = issue {
        let _ = write!(
            lines,
            "\n{} · {} consecutive failures",
            category(&issue.problem),
            issue.attempts
        );
    }
    if let Some(until) = issue.and_then(|f| f.blocked_until(now)) {
        let _ = write!(
            lines,
            "\nProvider pause · {} seconds remaining",
            (until - now).num_seconds()
        );
    }
    if automatic {
        let next = activity.due(account, issue, now).map_or_else(
            || "Waiting for an action".to_owned(),
            |at| format!("Next check in {} seconds", (at - now).num_seconds().max(0)),
        );
        let _ = write!(lines, "\n{next}");
    }
    lines
}

impl Daymark {
    pub(super) fn diagnostic_snapshot(&self) -> String {
        let now = Utc::now();
        let mode = if self.profile.demo {
            "Sample"
        } else {
            "Regular"
        };
        let sync = if !self.options.sync {
            "Manual"
        } else if self.paused.is_some() {
            "Paused by network or power settings"
        } else {
            "Automatic"
        };
        let mut lines = format!(
            "Daymark {} · {} · Windows {}\n{mode} profile · {sync} · Read-only\n{} connected · {} unreadable downloads\n",
            env!("CARGO_PKG_VERSION"),
            revision(),
            std::env::consts::ARCH,
            self.accounts.len(),
            self.broken.len()
        );
        if let Some(job) = &self.job {
            let _ = writeln!(
                lines,
                "In progress · {} · {}",
                job.provider.name(),
                job.operation.label()
            );
        }
        if let Some(last) = &self.activity.last {
            let _ = writeln!(lines, "Last request · {}", last.summary());
        }
        for (i, a) in self.accounts.iter().enumerate() {
            let summary = account_summary(
                a,
                i,
                self.issues.get(&a.id),
                self.activity.changes.get(&a.id).copied(),
                now,
                self.options.sync && self.paused.is_none(),
                &self.activity,
            );
            let _ = writeln!(lines, "\n{summary}");
        }
        lines
    }
}

#[derive(Default)]
pub struct Activity {
    pub last: Option<Attempt>,
    pub changes: HashMap<Uuid, Changes>,
    pub preview: String,
    pub deferred: HashMap<Uuid, Instant<Utc>>,
    pub batch: Option<Batch>,
}

impl Activity {
    pub(super) fn due(
        &self,
        account: &Account,
        issue: Option<&Failure>,
        now: Instant<Utc>,
    ) -> Option<Instant<Utc>> {
        let planned = refresh_due(account, issue, now)?;
        Some(
            self.deferred
                .get(&account.id)
                .copied()
                .unwrap_or(planned)
                .max(planned),
        )
    }
}

#[derive(Default)]
pub struct Batch {
    pub complete: usize,
    pub failed: usize,
    pub skipped: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn support_preview_contains_counts_without_event_or_connection_data() {
        let now = Utc::now();
        let account = Account {
            id: Uuid::new_v4(),
            provider: Provider::Google,
            label: "secret@example.test".into(),
            selected: Selection::from(["personal-secret".into()]),
            sources: vec![],
            events: demo::calendar(now.date_naive()).events,
            updates: Default::default(),
            links: Default::default(),
            start: now - Span::days(90),
            end: now + Span::days(365),
            refreshed: now - Span::minutes(37),
        };
        let failure = Failure::after(None, Problem::Busy(Duration::from_secs(80)), now);
        let mut activity = Activity::default();
        let report = account_summary(
            &account,
            0,
            Some(&failure),
            Some(Changes::default()),
            now,
            true,
            &activity,
        );
        activity
            .deferred
            .insert(account.id, now + Span::minutes(15));
        let cancelled = account_summary(&account, 0, Some(&failure), None, now, true, &activity);
        assert!(cancelled.contains("Next check in 900 seconds"));
        for text in [
            "secret",
            "@",
            "Design review",
            "personal",
            account.id.to_string().as_str(),
        ] {
            assert!(!report.contains(text));
        }
        assert!(
            report.contains("Google")
                && report.contains("37 minutes")
                && report.contains("80 seconds")
        );
        assert!(report.contains("Provider pause") && report.contains("12 appointments"));
    }
}
