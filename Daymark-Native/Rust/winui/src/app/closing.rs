use super::*;
use crate::tray;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CloseMode {
    #[default]
    Ask,
    Tray,
    Exit,
}

impl CloseMode {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Tray, Self::Exit];
    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "Ask on next close",
            Self::Tray => "Keep running in the tray",
            Self::Exit => "Quit Daymark",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    Choose,
    Unsaved { remember: bool },
    Leave,
}

impl Daymark {
    pub fn editing(&self) -> bool {
        let page = if self.page == Page::Confirm {
            self.previous
        } else {
            self.page
        };
        matches!(page, Page::Edit | Page::TaskEdit)
            || (page == Page::Quick && !self.quick.trim().is_empty())
    }
    fn changed(&self) -> bool {
        match if self.page == Page::Confirm {
            self.previous
        } else {
            self.page
        } {
            Page::Edit => {
                self.baseline.as_ref() != Some(&self.draft)
                    || (!self.draft.event.title.trim().is_empty()
                        && self.draft.event.series_id.is_none()
                        && !self
                            .library
                            .doc
                            .events
                            .iter()
                            .any(|e| e.id == self.draft.event.id))
            }
            Page::Quick => !self.quick.trim().is_empty(),
            Page::TaskEdit => {
                let original = self.library.doc.tasks.iter().find(|t| t.id == self.task.id);
                if let Some(old) = original {
                    *old != self.task
                        || self.tasks.estimate
                            != old
                                .estimate_minutes
                                .map(|n| n.to_string())
                                .unwrap_or_default()
                        || self.task_date != old.due_date.map(|d| d.to_string()).unwrap_or_default()
                } else {
                    !self.task.title.is_empty()
                        || !self.task.notes.is_empty()
                        || !self.task_date.is_empty()
                        || self.task.is_important
                        || !self.tasks.estimate.is_empty()
                        || self.task.list
                            != self
                                .tasks
                                .list
                                .clone()
                                .or_else(|| self.options.task_list.clone())
                                .unwrap_or_default()
                }
            }
            _ => false,
        }
    }
    pub(super) fn guard_navigation(&mut self, message: &Message) -> bool {
        if !matches!(
            message,
            Message::Page(_)
                | Message::New(..)
                | Message::DraftRange(_)
                | Message::Show(..)
                | Message::Select(..)
                | Message::ScheduleDay(_)
                | Message::Mode(_)
                | Message::Search(_)
                | Message::Plan(planning::Request::Find(_) | planning::Request::Block(_))
        ) {
            return false;
        }
        if self.prompt.is_some() {
            return true;
        }
        if self.page == Page::Confirm
            && matches!(message,Message::Page(page) if *page==self.previous)
        {
            return false;
        }
        if self.changed() {
            self.pending = Some(Box::new(message.clone()));
            self.prompt = Some(Prompt::Leave);
            return true;
        }
        false
    }
    fn set_close_mode(&mut self, mode: CloseMode) -> Check<()> {
        let previous = self.options.close;
        self.options.close = mode;
        if let Err(e) = self.preferences() {
            self.options.close = previous;
            return Err(e);
        }
        Ok(())
    }
    fn quit(&mut self, ctx: &ComponentContext<Self>, remember: bool) -> Check<()> {
        if remember {
            self.set_close_mode(CloseMode::Exit)?;
        }
        let _ = self.persist_bounds();
        let _ = self.profile.put("timeline.json", &self.viewport.get());
        tray::allow_exit(true);
        if ctx.close_window() {
            Ok(())
        } else {
            tray::allow_exit(false);
            tray::show();
            Err("Couldn’t close the window. Please try again.")
        }
    }
    fn request_exit(&mut self, ctx: &ComponentContext<Self>, remember: bool) -> Check<()> {
        if self.editing() {
            if tray::hidden() {
                tray::show()
            }
            self.prompt = Some(Prompt::Unsaved { remember });
            Ok(())
        } else {
            self.quit(ctx, remember)
        }
    }
    fn keep_open(&mut self, remember: bool) -> Check<()> {
        if !tray::hide() {
            return Err("Windows couldn’t add Daymark to the tray. Your calendar is still open.");
        }
        if remember && let Err(error) = self.set_close_mode(CloseMode::Tray) {
            tray::show();
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn closing(&mut self, msg: Message, ctx: &ComponentContext<Self>) -> Check<()> {
        use ContentDialogResult::{Primary, Secondary};
        match msg {
            Message::Hooked(ok) => {
                self.hooked = ok;
                if !ok {
                    return Err("The Windows tray is unavailable. Closing the window will quit.");
                }
            }
            Message::CloseSetting(mode) => self.set_close_mode(mode)?,
            Message::Restored(reminders) => {
                if reminders && self.recovery.is_none() && !self.editing() && self.prompt.is_none()
                {
                    self.navigate(Page::Reminders)
                }
            }
            Message::Close if self.prompt.is_none() => match self.options.close {
                CloseMode::Ask => self.prompt = Some(Prompt::Choose),
                CloseMode::Tray => self.keep_open(false)?,
                CloseMode::Exit => self.request_exit(ctx, false)?,
            },
            Message::Quit if self.prompt.is_none() => self.request_exit(ctx, false)?,
            Message::Answer(result) => match (self.prompt.take(), result) {
                (Some(Prompt::Choose), Primary) => self.keep_open(true)?,
                (Some(Prompt::Choose), Secondary) => self.request_exit(ctx, true)?,
                (Some(Prompt::Unsaved { remember }), Primary) => self.quit(ctx, remember)?,
                (Some(Prompt::Leave), Primary) => {
                    if let Some(request) = self.pending.take() {
                        self.navigate(Page::Calendar);
                        self.update(*request, ctx);
                    }
                }
                (Some(Prompt::Leave), _) => self.pending = None,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_close_asks_and_explicit_choices_round_trip() {
        let old: Options = serde_json::from_str(r#"{"sync":false}"#).unwrap();
        assert_eq!(old.close, CloseMode::Ask);
        for choice in CloseMode::ALL {
            let settings = Options {
                close: choice,
                ..Options::default()
            };
            let saved = serde_json::to_vec(&settings).unwrap();
            assert_eq!(
                serde_json::from_slice::<Options>(&saved).unwrap().close,
                choice
            );
        }
    }
}
