use super::*;
use daymark_calendar::search::{Field as Part, Query, Range};

#[derive(Clone, Default)]
pub struct Filters {
    pub field: Part,
    pub calendar: Option<String>,
    pub limited: bool,
    pub start: String,
    pub end: String,
}
#[derive(Clone)]
pub enum Filter {
    Field(usize),
    Calendar(Option<String>),
    Limited(bool),
    Start(String),
    End(String),
    Reset,
}
impl Filters {
    pub fn range(&self) -> Check<Range> {
        Range::inclusive(&self.start, &self.end)
    }
    pub fn new(day: Date) -> Self {
        Self {
            start: day.to_string(),
            end: (day + Span::days(365)).to_string(),
            ..Self::default()
        }
    }
    fn apply(&mut self, filter: Filter, day: Date) {
        match filter {
            Filter::Field(index) => self.field = Part::ALL.get(index).copied().unwrap_or_default(),
            Filter::Calendar(name) => self.calendar = name,
            Filter::Limited(value) => self.limited = value,
            Filter::Start(value) => self.start = value,
            Filter::End(value) => self.end = value,
            Filter::Reset => *self = Self::new(day),
        }
    }
}
impl Daymark {
    pub(super) fn filter(&mut self, change: Filter) {
        match self.page {
            Page::Search => {
                self.filters.apply(change, self.date);
                self.find();
            }
            Page::Export => self.export.apply(change, self.date),
            _ => {}
        }
    }
    pub(super) fn find(&mut self) {
        if self.query.trim().is_empty() {
            self.results.clear();
            self.total_hits = 0;
            self.filters = Filters::new(self.date);
            if self.page == Page::Search {
                self.page = Page::Calendar;
            }
            return;
        }
        self.page = Page::Search;
        self.notice.clear();
        let search = || {
            let range = self
                .filters
                .limited
                .then(|| self.filters.range())
                .transpose()?;
            Query {
                text: &self.query,
                calendar: self.filters.calendar.as_deref(),
                field: self.filters.field,
                range,
                anchor: self.date,
                display: self.display,
                hidden: &self.options.hidden,
            }
            .find(self.all_events())
        };
        match search() {
            Ok(found) => {
                self.results = found.events;
                self.total_hits = found.total;
            }
            Err(err) => {
                self.results.clear();
                self.total_hits = 0;
                self.error(err);
            }
        }
    }
}
