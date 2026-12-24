//! A horizontal progress bar.
//!
//! The bar fills its own rectangle with white, outlines it with a thin black
//! border and draws a fill from the left edge whose width is
//! proportional to the completed share.

use std::convert::Infallible;

use taffy::Style;

use crate::color::{BLACK, Color, WHITE};
use crate::device::AppContext;
use crate::geom::BorderSpec;
use crate::unit::scale_by_dpi;
use crate::view::THICKNESS_MEDIUM;

use super::{Component, LaidOut};

/// The filled share of `width`, with `value` clamped to `total` and an empty
/// bar when `total` is zero.
fn fill_width(value: u32, total: u32, width: i32) -> i32 {
    if total == 0 || width <= 0 {
        return 0;
    }
    let filled = value.min(total) as u64;
    ((width as u64 * filled) / total as u64) as i32
}

/// A read-only progress bar that emits nothing.
#[derive(crate::view::component::Component)]
pub struct ProgressBar {
    #[rect]
    rect: LaidOut,
    value: u32,
    total: u32,
    color: Color,
    style: Style,
}

impl ProgressBar {
    /// A bar showing `value` of `total` steps, filled in black.
    pub fn new(value: u32, total: u32) -> Self {
        Self {
            rect: LaidOut::default(),
            value,
            total,
            color: BLACK,
            style: Style::default(),
        }
    }

    /// The colour of the completed share.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Replaces the completed and total step counts. The caller repaints.
    pub fn set(&mut self, value: u32, total: u32) {
        self.value = value;
        self.total = total;
    }

    /// The taffy style that places and sizes the bar in its parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Replaces the taffy style that places and sizes the bar. The caller
    /// relayouts.
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }
}

impl Component for ProgressBar {
    type Output = Infallible;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect)))]
    fn render(&self, context: &mut AppContext) {
        let (fb, _, dpi) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, WHITE);

        let fill = fill_width(self.value, self.total, self.rect.width() as i32);
        if fill > 0 {
            fb.draw_rectangle(
                &rect![
                    self.rect.min.x,
                    self.rect.min.y,
                    self.rect.min.x + fill,
                    self.rect.max.y
                ],
                self.color,
            );
        }

        fb.draw_rectangle_outline(
            &self.rect,
            &BorderSpec {
                thickness: scale_by_dpi(THICKNESS_MEDIUM, dpi) as u16,
                color: BLACK,
            },
        );
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    fn opaque(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_width_is_proportional_and_clamped() {
        assert_eq!(fill_width(0, 10, 100), 0);
        assert_eq!(fill_width(3, 10, 100), 30);
        assert_eq!(fill_width(10, 10, 100), 100);
        assert_eq!(fill_width(15, 10, 100), 100);
        assert_eq!(fill_width(5, 0, 100), 0);
        assert_eq!(fill_width(0, 0, 100), 0);
        assert_eq!(fill_width(5, 10, 0), 0);
    }

    #[test]
    fn bar_is_opaque() {
        assert!(ProgressBar::new(0, 1).opaque());
    }
}
