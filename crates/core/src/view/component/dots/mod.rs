//! Waiting dots that appear one after another.
//!
//! The component always measures as three dots wide, whatever number is
//! visible, so stepping the dots moves neither itself nor its neighbours. It
//! fills its rectangle white and draws the visible dots left-aligned on the
//! same baseline as [`Label`](super::Label). It owns no timer: the owner steps
//! and repaints it.

use std::cell::Cell;
use std::convert::Infallible;

use taffy::{AvailableSpace, Size, Style};

use crate::color::{Color, TEXT_NORMAL, WHITE};
use crate::device::AppContext;
use crate::font::{self, NORMAL_STYLE, font_from_style};

use super::{Component, LaidOut};

const ALL_DOTS: &str = "...";

/// A measured size and the dpi it was measured at.
#[derive(Clone, Copy)]
struct Measured {
    dpi: u16,
    size: Size<f32>,
}

/// Waiting dots that fill their rectangle white and emit nothing.
#[derive(crate::view::component::Component)]
pub struct Dots {
    #[rect]
    rect: LaidOut,
    visible: u8,
    font: font::Style,
    color: Color,
    style: Style,
    measured: Cell<Option<Measured>>,
}

impl Dots {
    /// Dots with none visible, in the normal font and the normal text colour.
    pub fn new() -> Self {
        Self {
            rect: LaidOut::default(),
            visible: 0,
            font: NORMAL_STYLE,
            color: TEXT_NORMAL[1],
            style: Style::default(),
            measured: Cell::new(None),
        }
    }

    /// The font the dots are drawn in.
    pub fn with_font(mut self, font: font::Style) -> Self {
        self.font = font;
        self
    }

    /// The colour the dots are drawn in.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The taffy style that places the dots in their parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Advances the visible dots from none to one, two, three and back to none.
    pub fn step(&mut self) {
        self.visible = (self.visible + 1) % 4;
    }
}

impl Default for Dots {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Dots {
    type Output = Infallible;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect)))]
    fn render(&self, context: &mut AppContext) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, WHITE);
        if self.visible == 0 {
            return;
        }
        let font = font_from_style(fonts, &self.font, dpi);
        let text = &ALL_DOTS[..self.visible as usize];
        let plan = font.plan(text, Some(self.rect.width() as i32), None);
        font.render(fb, self.color, &plan, pt!(self.rect.min.x, self.rect.max.y));
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    fn opaque(&self) -> bool {
        true
    }

    /// The width of three dots by the font's x-height, regardless of how many
    /// dots are visible. The last measurement is reused while the dpi stays the
    /// same.
    fn measure(
        &self,
        context: &mut AppContext,
        _known: Size<Option<f32>>,
        _available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        if let Some(measured) = self.measured.get()
            && measured.dpi == dpi
        {
            return Some(measured.size);
        }

        let font = font_from_style(fonts, &self.font, dpi);
        let plan = font.plan(ALL_DOTS, None, None);
        let size = Size {
            width: plan.width as f32,
            height: font.x_heights.0 as f32,
        };
        self.measured.set(Some(Measured { dpi, size }));
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, Refresh};
    use taffy::{AlignItems, JustifyContent};

    const UNBOUNDED: Size<AvailableSpace> = Size {
        width: AvailableSpace::MaxContent,
        height: AvailableSpace::MaxContent,
    };

    const UNKNOWN: Size<Option<f32>> = Size {
        width: None,
        height: None,
    };

    #[derive(crate::view::component::Component)]
    struct Parent {
        #[rect]
        rect: LaidOut,
        #[child]
        dots: Dots,
    }

    impl Component for Parent {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Style::default()
            }
        }
    }

    #[tokio::test]
    async fn measure_is_the_width_of_three_dots_by_the_x_height() {
        let mut context = create_test_context().await;
        let dots = Dots::new();
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let width = font.plan(ALL_DOTS, None, None).width;
        let x_height = font.x_heights.0;

        let size = dots
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("dots are measured");

        assert_eq!(size.width, width as f32);
        assert_eq!(size.height, x_height as f32);
    }

    #[tokio::test]
    async fn step_cycles_the_visible_count_and_keeps_the_rectangle() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let mut parent = Parent {
            rect: LaidOut::default(),
            dots: Dots::default(),
        };
        let bounds = Rectangle::new(Point::new(0, 0), Point::new(300, 100));
        layout
            .compute(&mut parent, bounds, &mut context)
            .expect("layout succeeds");
        let initial = *parent.dots.rect();
        assert_eq!(parent.dots.visible, 0);

        for expected in [1, 2, 3, 0] {
            parent.dots.step();
            assert_eq!(parent.dots.visible, expected);
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");
            assert_eq!(*parent.dots.rect(), initial, "step {expected}");
        }
    }

    #[test]
    fn dots_have_static_refresh() {
        let dots = Dots::default();
        assert_eq!(dots.refresh(), Refresh::Static);
    }
}
