//! One Pull request row: its title line and its Build status line.

use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentageAuto, Size, Style,
};

use crate::color::{Accent, Color, GRAY08, TEXT_NORMAL, WHITE};
use crate::device::AppContext;
use crate::fl;
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;
use crate::github::builds::{BuildStatus, NoBuildReason};
use crate::unit::scale_by_dpi;
use crate::view::component::{
    Children, Component, Ctx, Dots, Label, LaidOut, Node, ProgressBar, Stack, Tag, node,
};
use crate::view::{BIG_BAR_HEIGHT, Event, THICKNESS_SMALL};

use super::super::model::{Entry, EntryStatus};
use super::{list_bold_font, list_font, time_since};

/// A ready row was tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chosen;

/// One Pull request row.
#[derive(crate::view::component::Component)]
pub(super) struct Row {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) title: Label,
    #[child]
    pub(super) status: Label,
    #[child]
    pub(super) progress: Option<ProgressBar>,
    #[child]
    pub(super) dots: Option<Dots>,
    #[child]
    pub(super) byline: Label,
    #[child]
    pub(super) draft: Option<Tag>,
    #[child]
    pub(super) fork: Option<Tag>,
    dpi: u16,
    color_samples: usize,
    ready: bool,
}

fn progress_style(dpi: u16) -> Style {
    Style {
        flex_shrink: 0.0,
        size: Size {
            width: Dimension::length(scale_by_dpi(160.0, dpi)),
            height: Dimension::length(scale_by_dpi(18.0, dpi)),
        },
        ..Style::default()
    }
}

fn row_label_style() -> Style {
    Style {
        size: Size {
            width: Dimension::percent(1.0),
            height: Dimension::auto(),
        },
        flex_shrink: 1.0,
        min_size: Size {
            width: LengthPercentageAuto::length(0.0),
            height: LengthPercentageAuto::auto(),
        },
        ..Style::default()
    }
}

impl Row {
    /// Builds a row from `entry` at `now` for a display of `dpi` with
    /// `color_samples` samples per pixel.
    pub(super) fn new(
        entry: &Entry,
        now: chrono::DateTime<chrono::Utc>,
        dpi: u16,
        color_samples: usize,
    ) -> Self {
        let mut row = Self {
            rect: LaidOut::default(),
            title: Label::new(String::new()).with_style(row_label_style()),
            status: Label::new(String::new())
                .with_font(list_bold_font())
                .with_style(Style {
                    flex_shrink: 0.0,
                    ..Style::default()
                }),
            progress: None,
            dots: None,
            byline: Label::new(String::new())
                .with_font(list_font())
                .with_style(Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: LengthPercentageAuto::length(0.0),
                        height: LengthPercentageAuto::auto(),
                    },
                    ..Style::default()
                }),
            draft: None,
            fork: None,
            dpi,
            color_samples,
            ready: false,
        };
        row.set_entry(entry, now);
        row
    }

    /// Updates the row from `entry` and `now` without changing its height.
    pub(super) fn set_entry(&mut self, entry: &Entry, now: chrono::DateTime<chrono::Utc>) {
        let ready = matches!(&entry.status, EntryStatus::Known(BuildStatus::Ready { .. }));
        self.ready = ready;
        let text_color = if ready {
            TEXT_NORMAL[1]
        } else {
            TEXT_NORMAL[2]
        };
        let status_color = match &entry.status {
            EntryStatus::Known(BuildStatus::Ready { .. }) => {
                Accent::Green.color(self.color_samples)
            }
            EntryStatus::Known(BuildStatus::Building { .. }) => {
                Accent::Blue.color(self.color_samples)
            }
            EntryStatus::Known(BuildStatus::Failed { .. }) if self.color_samples > 1 => {
                Accent::Red.color(self.color_samples)
            }
            _ => TEXT_NORMAL[2],
        };

        self.title.set_text(fl!(
            "ota-pull-request-title",
            number = entry.pull_request.number,
            title = entry.pull_request.title.as_str()
        ));
        self.title.set_color(text_color);

        let author = entry.pull_request.author();
        let byline = match &entry.pull_request.updated_at {
            Some(updated_at) => fl!(
                "ota-pull-request-byline",
                author = author,
                age = time_since(now, *updated_at)
            ),
            None => author.to_owned(),
        };
        self.byline.set_text(byline);
        self.byline.set_color(text_color);

        let mut progress = None;
        let mut checking = false;
        let status_text = match &entry.status {
            EntryStatus::Checking => {
                checking = true;
                fl!("ota-build-checking")
            }
            EntryStatus::Unavailable => fl!("ota-build-unavailable"),
            EntryStatus::Known(BuildStatus::Ready { .. }) => fl!("ota-build-ready"),
            EntryStatus::Known(BuildStatus::Building {
                steps_done: done,
                steps_total: total,
                ..
            }) => {
                let (done, total) = (*done, *total);
                progress = Some((done, total));
                fl!("ota-build-building", done = done, total = total)
            }
            EntryStatus::Known(BuildStatus::Failed { .. }) => fl!("ota-build-failed"),
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Skipped)) => {
                fl!("ota-build-none")
            }
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Expired)) => {
                fl!("ota-build-expired")
            }
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Waiting)) => {
                fl!("ota-build-waiting")
            }
        };
        self.status.set_text(status_text);
        self.status.set_color(status_color);

        match progress {
            Some((done, total)) => match self.progress.as_mut() {
                Some(bar) => bar.set(done, total),
                None => {
                    self.progress = Some(
                        ProgressBar::new(done, total)
                            .with_color(status_color)
                            .with_style(progress_style(self.dpi)),
                    );
                }
            },
            None => self.progress = None,
        }

        if checking && self.dots.is_none() {
            self.dots = Some(
                Dots::new()
                    .with_font(list_font())
                    .with_color(status_color)
                    .with_style(Style {
                        flex_shrink: 0.0,
                        ..Style::default()
                    }),
            );
        } else if !checking {
            self.dots = None;
        }

        let draft = entry.pull_request.draft;
        let fork = entry.pull_request.is_fork();
        let tag_color = |accent: Accent| {
            if ready {
                accent.color(self.color_samples)
            } else {
                text_color
            }
        };
        let (draft_color, fork_color) = (tag_color(Accent::Gray), tag_color(Accent::Blue));
        Self::sync_tag(
            &mut self.draft,
            draft,
            fl!("ota-pull-request-draft"),
            draft_color,
            self.dpi,
        );
        Self::sync_tag(
            &mut self.fork,
            fork,
            fl!("ota-pull-request-fork"),
            fork_color,
            self.dpi,
        );
    }

    fn sync_tag(tag: &mut Option<Tag>, shown: bool, text: String, color: Color, dpi: u16) {
        match (shown, tag.as_mut()) {
            (true, Some(tag)) => tag.set_color(color),
            (true, None) => {
                *tag = Some(Tag::new(text, dpi).with_font(list_font()).with_color(color));
            }
            (false, _) => *tag = None,
        }
    }

    /// Steps the checking dots, if the row is checking, and returns their
    /// rectangle.
    pub(super) fn step_dots(&mut self) -> Option<Rectangle> {
        let dots = self.dots.as_mut()?;
        dots.step();
        Some(*dots.rect())
    }
}

impl Component for Row {
    type Output = Chosen;

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(event = ?evt, ready = self.ready), ret)
    )]
    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<Chosen>) -> bool {
        match evt {
            Event::Gesture(GestureEvent::Tap(_)) => {
                if self.ready {
                    ctx.emit(Chosen);
                }
                true
            }
            _ => false,
        }
    }

    fn layout(&self) -> Node<'_> {
        let mut status = Stack::row([node(&self.status)]);
        if let Some(dots) = &self.dots {
            status = status.child(node(dots));
        }
        let status = status
            .with_style(Style {
                flex_shrink: 0.0,
                align_items: AlignItems::CENTER,
                ..Style::default()
            })
            .gap(scale_by_dpi(4.0, self.dpi));
        let mut line = Stack::row([status.into()]);
        if let Some(progress) = &self.progress {
            line = line.child(node(progress));
        }
        line = line.child(node(&self.byline));
        if let Some(draft) = &self.draft {
            line = line.child(node(draft));
        }
        if let Some(fork) = &self.fork {
            line = line.child(node(fork));
        }
        let line = line
            .with_style(Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::length(scale_by_dpi(44.0, self.dpi)),
                },
                align_items: AlignItems::CENTER,
                ..Style::default()
            })
            .gap(scale_by_dpi(16.0, self.dpi));
        Node::group([node(&self.title), line.into()])
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    fn render(&self, context: &mut AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, WHITE);
        let thickness = scale_by_dpi(THICKNESS_SMALL, self.dpi) as i32;
        let top = self.rect.max.y - thickness;
        let line = rect![self.rect.min.x, top, self.rect.max.x, self.rect.max.y];
        fb.draw_rectangle(&line, GRAY08);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        let padding = scale_by_dpi(40.0, self.dpi);
        Style {
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::STRETCH,
            flex_shrink: 0.0,
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::length(scale_by_dpi(BIG_BAR_HEIGHT, self.dpi)),
            },
            padding: taffy::Rect {
                left: taffy::LengthPercentage::length(padding),
                right: taffy::LengthPercentage::length(padding),
                top: taffy::LengthPercentage::length(0.0),
                bottom: taffy::LengthPercentage::length(0.0),
            },
            gap: Size {
                width: taffy::LengthPercentage::length(0.0),
                height: taffy::LengthPercentage::length(scale_by_dpi(24.0, self.dpi)),
            },
            ..Style::default()
        }
    }
}
