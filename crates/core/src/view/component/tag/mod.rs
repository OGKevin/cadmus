//! A short text in a thin border, such as a Draft marker in a list row.

use std::convert::Infallible;

use taffy::{AlignItems, FlexDirection, JustifyContent, LengthPercentage, Rect, Style};

use crate::color::{Color, TEXT_NORMAL};
use crate::device::AppContext;
use crate::font;
use crate::geom::BorderSpec;
use crate::unit::scale_by_dpi;
use crate::view::THICKNESS_SMALL;

use super::{Component, Label, LaidOut};

/// A bordered label that emits nothing. Its border and text share one colour.
#[derive(crate::view::component::Component)]
pub struct Tag {
    #[rect]
    rect: LaidOut,
    #[child]
    label: Label,
    thickness: u16,
    style: Style,
}

impl Tag {
    /// A tag in the normal font and text colour, for a display of `dpi`.
    pub fn new(text: impl Into<String>, dpi: u16) -> Self {
        let pad = LengthPercentage::length(scale_by_dpi(12.0, dpi));
        Self {
            rect: LaidOut::default(),
            label: Label::new(text).with_color(TEXT_NORMAL[1]),
            thickness: scale_by_dpi(THICKNESS_SMALL, dpi) as u16,
            style: Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                flex_shrink: 0.0,
                padding: Rect {
                    left: pad,
                    right: pad,
                    top: pad,
                    bottom: pad,
                },
                ..Style::default()
            },
        }
    }

    /// The font of the text.
    pub fn with_font(mut self, font: font::Style) -> Self {
        self.label = self.label.with_font(font);
        self
    }

    /// The colour of the border and the text.
    pub fn with_color(mut self, color: Color) -> Self {
        self.set_color(color);
        self
    }

    /// Replaces the colour of the border and the text. The caller repaints.
    pub fn set_color(&mut self, color: Color) {
        self.label.set_color(color);
    }

    /// The colour of the border and the text.
    pub fn color(&self) -> Color {
        self.label.color()
    }
}

impl Component for Tag {
    type Output = Infallible;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect)))]
    fn render(&self, context: &mut AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        fb.draw_rectangle_outline(
            &self.rect,
            &BorderSpec {
                thickness: self.thickness,
                color: self.color(),
            },
        );
    }

    fn style(&self) -> Style {
        self.style.clone()
    }
}
