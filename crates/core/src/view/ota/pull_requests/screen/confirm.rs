//! The modal confirmation box for installing one Pull request Build.

use std::convert::Infallible;

use chrono::{DateTime, Utc};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Position, Rect, Size, Style,
};

use crate::color::BLACK;
use crate::fl;
use crate::gesture::GestureEvent;
use crate::input::DeviceEvent;
use crate::unit::scale_by_dpi;
use crate::view::Event;
use crate::view::component::{
    Button, Children, Component, Content, Ctx, Frame, LaidOut, Node, Stack, Tapped, Text, node,
};

use super::super::model::Confirmation;
use super::{bold_font, list_font, time_since};

/// What the confirmation box reports to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfirmOutput {
    Cancel,
    Install,
}

/// The fork warning with its vertical rule.
#[derive(crate::view::component::Component)]
pub(super) struct ForkWarning {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) text: Text,
    rule_width: i32,
}

impl ForkWarning {
    fn new(text: String, dpi: u16) -> Self {
        let rule_width = scale_by_dpi(6.0, dpi) as i32;
        let gap = scale_by_dpi(28.0, dpi);
        let left = LengthPercentageAuto::length(rule_width as f32 + gap);
        Self {
            rect: LaidOut::default(),
            text: Text::new(text).with_font(list_font()).with_style(Style {
                margin: Rect {
                    left,
                    right: LengthPercentageAuto::length(0.0),
                    top: LengthPercentageAuto::length(0.0),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                ..Style::default()
            }),
            rule_width,
        }
    }
}

impl Component for ForkWarning {
    type Output = Infallible;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    fn render(&self, context: &mut crate::device::AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        let bar = rect![
            self.rect.min.x,
            self.rect.min.y,
            self.rect.min.x + self.rule_width,
            self.rect.max.y
        ];
        fb.draw_rectangle(&bar, BLACK);
    }

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::STRETCH,
            ..Style::default()
        }
    }
}

/// A full-screen modal layer that paints only a centred framed box.
#[derive(crate::view::component::Component)]
pub(super) struct Confirm {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) frame: Frame,
    #[child]
    pub(super) title: Text,
    #[child]
    pub(super) author: Text,
    #[child]
    pub(super) build: Text,
    #[child]
    pub(super) fork: Option<ForkWarning>,
    #[child(on = Self::on_cancel)]
    pub(super) cancel: Button,
    #[child(on = Self::on_install)]
    pub(super) install: Button,
    padding: f32,
    gap: f32,
    button_gap: f32,
    button_above: f32,
}

impl Confirm {
    /// Builds the box for `confirmation` at `now` for a display of `dpi`.
    pub(super) fn new(confirmation: &Confirmation, now: DateTime<Utc>, dpi: u16) -> Self {
        let head: String = confirmation.head_sha.chars().take(7).collect();
        let build = match confirmation.finished {
            Some(finished) => fl!(
                "ota-confirm-build",
                commit = head.as_str(),
                age = time_since(now, finished)
            ),
            None => fl!("ota-confirm-build-undated", commit = head.as_str()),
        };
        let label_style = Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            flex_shrink: 0.0,
            min_size: Size {
                width: LengthPercentageAuto::length(0.0),
                height: LengthPercentageAuto::auto(),
            },
            ..Style::default()
        };
        let button_height = scale_by_dpi(96.0, dpi);
        let button_style = Style {
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            flex_shrink: 0.0,
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(button_height),
            },
            ..Style::default()
        };
        Self {
            rect: LaidOut::default(),
            frame: Frame::new(dpi).with_style(Style {
                size: Size {
                    width: Dimension::percent(0.84),
                    height: Dimension::auto(),
                },
                flex_shrink: 0.0,
                ..Style::default()
            }),
            title: Text::new(fl!(
                "ota-pull-request-title",
                number = confirmation.number,
                title = confirmation.title.as_str()
            ))
            .with_font(bold_font())
            .with_style(label_style.clone()),
            author: Text::new(fl!(
                "ota-confirm-author",
                author = confirmation.author.as_str()
            ))
            .with_font(list_font())
            .with_style(label_style.clone()),
            build: Text::new(build)
                .with_font(list_font())
                .with_style(label_style),
            fork: confirmation
                .fork
                .then(|| ForkWarning::new(fl!("ota-confirm-fork"), dpi)),
            cancel: Button::new(Content::Text(fl!("cancel"))).with_style(button_style.clone()),
            install: Button::new(Content::Text(fl!("ota-confirm-install")))
                .with_style(button_style),
            padding: scale_by_dpi(48.0, dpi),
            gap: scale_by_dpi(28.0, dpi),
            button_gap: scale_by_dpi(40.0, dpi),
            button_above: scale_by_dpi(20.0, dpi),
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_cancel(&mut self, _: Tapped, ctx: &mut Ctx<ConfirmOutput>) {
        ctx.emit(ConfirmOutput::Cancel);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_install(&mut self, _: Tapped, ctx: &mut Ctx<ConfirmOutput>) {
        ctx.emit(ConfirmOutput::Install);
    }
}

impl Component for Confirm {
    type Output = ConfirmOutput;

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(event = ?evt), ret)
    )]
    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<ConfirmOutput>) -> bool {
        match evt {
            Event::Gesture(GestureEvent::Tap(point)) => {
                if !self.frame.rect().includes(*point) {
                    ctx.emit(ConfirmOutput::Cancel);
                }
                true
            }
            Event::Gesture(_) => true,
            Event::Device(DeviceEvent::Finger { .. }) => true,
            _ => false,
        }
    }

    fn layout(&self) -> Node<'_> {
        let mut content = Stack::column([node(&self.title), node(&self.author), node(&self.build)]);
        if let Some(fork) = &self.fork {
            content = content.child(node(fork));
        }
        let buttons = Stack::row([node(&self.cancel), node(&self.install)])
            .with_style(Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::auto(),
                },
                flex_shrink: 0.0,
                margin: Rect {
                    left: LengthPercentageAuto::length(0.0),
                    right: LengthPercentageAuto::length(0.0),
                    top: LengthPercentageAuto::length(self.button_above),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                ..Style::default()
            })
            .gap(self.button_gap);
        content = content.child(buttons);
        let content = content
            .with_style(Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::auto(),
                },
                flex_shrink: 0.0,
                align_items: AlignItems::STRETCH,
                padding: Rect {
                    left: LengthPercentage::length(self.padding),
                    right: LengthPercentage::length(self.padding),
                    top: LengthPercentage::length(self.padding),
                    bottom: LengthPercentage::length(self.padding),
                },
                ..Style::default()
            })
            .gap(self.gap);
        self.frame.around(content)
    }

    fn style(&self) -> Style {
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::length(0.0),
                right: LengthPercentageAuto::auto(),
                top: LengthPercentageAuto::length(0.0),
                bottom: LengthPercentageAuto::auto(),
            },
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::percent(1.0),
            },
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Style::default()
        }
    }
}
