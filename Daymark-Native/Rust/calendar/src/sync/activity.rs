//! Sync status for read-only calendars. This is deliberately separate from
//! event content, server messages, cursors and authorization data.
use super::{Account, Problem};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const INTERVAL_MINUTES: i64 = 15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

impl Changes {
    /// Compare the complete copies on this device. A calendar leaving the
    /// selection or an appointment aging out of the window is a local removal.
    pub fn between(old: Option<&Account>, new: &Account) -> Self {
        let Some(old) = old.filter(|a| a.id == new.id && a.provider == new.provider) else {
            return Self {
                added: new.events.len(),
                ..Self::default()
            };
        };
        let mut remaining: HashMap<_, _> = old.events.iter().map(|e| (e.id, e)).collect();
        let mut counts = Self::default();
        for event in &new.events {
            match remaining.remove(&event.id) {
                Some(prev)
                    if prev != event || old.links.get(&event.id) != new.links.get(&event.id) =>
                {
                    counts.updated += 1;
                }
                Some(_) => {}
                None => counts.added += 1,
            }
        }
        counts.removed = remaining.len();
        counts
    }

    pub fn summary(self) -> String {
        if self == Self::default() {
            return "No changes to saved appointments".into();
        }
        format!(
            "{} added, {} updated, {} removed from this PC",
            self.added, self.updated, self.removed
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub problem: Problem,
    pub attempts: u8,
    pub last_attempt: DateTime<Utc>,
    /// None means the connection needs an explicit action before retrying.
    pub automatic: Option<DateTime<Utc>>,
    /// Manual refresh can skip local delays but must honor a provider pause.
    pub limited_until: Option<DateTime<Utc>>,
}

impl Failure {
    pub fn after(previous: Option<&Self>, problem: Problem, now: DateTime<Utc>) -> Self {
        let attempts = previous
            .filter(|s| s.automatic.is_some())
            .map_or(1, |s| s.attempts.saturating_add(1));
        // A local state change (e.g. replacing a desktop registration)
        // must not shorten an outstanding pause from the service.
        let limited_until = previous
            .and_then(|f| f.blocked_until(now))
            .max(match problem {
                Problem::Busy(delay) => {
                    let seconds = delay.as_secs().clamp(1, i32::MAX as u64) as i64;
                    now.checked_add_signed(Duration::seconds(seconds))
                }
                _ => None,
            });
        let automatic = match problem {
            Problem::SignIn
            | Problem::Permission
            | Problem::Registration
            | Problem::Selection
            | Problem::WrongAccount
            | Problem::Limit
            | Problem::Duplicate
            | Problem::Unsupported
            | Problem::Browser
            | Problem::Declined => None,
            _ => {
                // Transient outages back off per account and stop growing
                // at one hour. A longer provider pause always wins.
                let minutes = (1_i64 << (attempts - 1).min(6)).min(60);
                now.checked_add_signed(Duration::minutes(minutes))
                    .max(limited_until)
            }
        };
        Self {
            problem,
            attempts,
            last_attempt: now,
            automatic,
            limited_until,
        }
    }

    /// Restoring a matching registration resolves the sign-in problem, but
    /// an earlier retry deadline still applies to this connection.
    pub fn after_repair(&self, now: DateTime<Utc>) -> Option<Self> {
        if !matches!(self.problem, Problem::Registration | Problem::SignIn) {
            return Some(self.clone());
        }
        let until = self.blocked_until(now)?;
        let delay = (until - now).to_std().ok()?;
        Some(Self {
            problem: Problem::Busy(delay),
            automatic: Some(until),
            ..self.clone()
        })
    }

    pub fn blocked_until(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.limited_until.filter(|until| *until > now)
    }
}

pub fn refresh_due(
    account: &Account,
    failure: Option<&Failure>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if account.selected.is_empty() {
        return None;
    }
    if let Some(failure) = failure {
        return failure.automatic;
    }
    // A backward device clock correction should not pause this account
    // until a previously incorrect clock reading catches up.
    if account.refreshed > now + Duration::minutes(INTERVAL_MINUTES) {
        return Some(now);
    }
    account
        .refreshed
        .checked_add_signed(Duration::minutes(INTERVAL_MINUTES))
}
