//! A line of text.
//!
//! The label is a leaf that the layout measures. Its box is as wide as the
//! planned text and as tall as the font's x-height, and the text is drawn with
//! its baseline on the bottom edge of the box. Placing the box therefore places
//! the x-height band of the text: centring the box centres the lower-case
//! letters. Ascenders and descenders overflow the box.

use std::cell::Cell;
use std::marker::PhantomData;

use taffy::{AvailableSpace, Size, Style};

use crate::color::{Color, TEXT_NORMAL};
use crate::device::AppContext;
use crate::font::{self, NORMAL_STYLE, font_from_style};

use super::{Component, LaidOut};

/// A measured size and the inputs it was measured for.
#[derive(Clone, Copy)]
struct Measured {
    max_width: Option<i32>,
    dpi: u16,
    size: Size<f32>,
}

/// A line of text that emits nothing. It is generic over the message type of
/// its parent, so that the parent can hold it as an unmapped child.
#[derive(crate::view::component::Component)]
pub struct Label<M> {
    #[rect]
    rect: LaidOut,
    text: String,
    font: font::Style,
    color: Color,
    style: Style,
    measured: Cell<Option<Measured>>,
    message: PhantomData<fn() -> M>,
}

impl<M> Label<M> {
    /// A label in the normal font and the normal text colour.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            rect: LaidOut::default(),
            text: text.into(),
            font: NORMAL_STYLE,
            color: TEXT_NORMAL[1],
            style: Style::default(),
            measured: Cell::new(None),
            message: PhantomData,
        }
    }

    /// The font the text is drawn in.
    pub fn with_font(mut self, font: font::Style) -> Self {
        self.font = font;
        self
    }

    /// The colour the text is drawn in.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The taffy style that places the label in its parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Replaces the taffy style that places the label. The caller relayouts.
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    /// Replaces the text. The caller relayouts.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.measured.set(None);
    }

    /// Replaces the colour. The caller repaints.
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The colour the text is drawn in.
    pub fn color(&self) -> Color {
        self.color
    }
}

impl<M> Component for Label<M> {
    type Message = M;

    fn render(&self, context: &mut AppContext) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &self.font, dpi);
        let plan = font.plan(&self.text, Some(self.rect.width() as i32), None);
        font.render(fb, self.color, &plan, pt!(self.rect.min.x, self.rect.max.y));
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    /// The planned text width, planned at the known or definite available width,
    /// by the x-height of the font. A min-content or max-content width plans the
    /// text without a limit. The last measurement is reused while its inputs
    /// stay the same, since a relayout measures the label again.
    fn measure(
        &self,
        context: &mut AppContext,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        let limit = known.width.or(match available.width {
            AvailableSpace::Definite(width) => Some(width),
            AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
        });
        let max_width = limit.map(|width| width.max(0.0).round() as i32);
        let (_, fonts, dpi) = context.framebuffer_and_fonts();

        if let Some(measured) = self.measured.get()
            && measured.max_width == max_width
            && measured.dpi == dpi
        {
            return Some(measured.size);
        }

        let font = font_from_style(fonts, &self.font, dpi);
        let plan = font.plan(&self.text, max_width, None);
        let size = Size {
            width: plan.width as f32,
            height: font.x_heights.0 as f32,
        };
        self.measured.set(Some(Measured {
            max_width,
            dpi,
            size,
        }));
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, KOBO_SCREENS};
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
        label: Label<()>,
    }

    impl Component for Parent {
        type Message = ();

        fn style(&self) -> Style {
            Style {
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Style::default()
            }
        }
    }

    fn natural(context: &mut AppContext, text: &str) -> (i32, u32) {
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        (font.plan(text, None, None).width, font.x_heights.0)
    }

    #[tokio::test]
    async fn measure_is_the_planned_width_by_the_x_height() {
        let mut context = create_test_context().await;
        let label = Label::<()>::new("Hello");
        let (width, x_height) = natural(&mut context, "Hello");

        let size = label
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("a label is measured");

        assert_eq!((size.width, size.height), (width as f32, x_height as f32));
    }

    #[tokio::test]
    async fn measure_plans_the_text_at_the_definite_available_width() {
        let mut context = create_test_context().await;
        let label = Label::<()>::new("A fairly long line of text that cannot fit");
        let (natural_width, _) = natural(&mut context, label.text());
        let available = Size {
            width: AvailableSpace::Definite(natural_width as f32 / 2.0),
            height: AvailableSpace::MaxContent,
        };

        let size = label
            .measure(&mut context, UNKNOWN, available)
            .expect("a label is measured");

        assert!(size.width < natural_width as f32);
    }

    #[tokio::test]
    async fn measure_is_reused_until_the_text_changes() {
        let mut context = create_test_context().await;
        let mut label = Label::<()>::new("a");
        let first = label.measure(&mut context, UNKNOWN, UNBOUNDED).unwrap();
        assert!(label.measured.get().is_some());

        label.set_text("a much longer text");
        assert!(label.measured.get().is_none());

        let second = label.measure(&mut context, UNKNOWN, UNBOUNDED).unwrap();
        assert!(second.width > first.width);
        assert_eq!(second.height, first.height);
    }

    #[tokio::test]
    async fn centring_the_box_centres_the_x_height_at_every_resolution() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let (text_width, x_height) = natural(&mut context, "Save");
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let bounds = Rectangle::new(Point::new(0, 0), Point::new(width, height));
            let mut parent = Parent {
                rect: LaidOut::default(),
                label: Label::new("Save"),
            };
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");

            let placed = *parent.label.rect();
            let label = format!("{width}x{height}");
            assert_eq!(placed.width() as i32, text_width, "width at {label}");
            assert_eq!(placed.height(), x_height, "height at {label}");
            assert!(
                (placed.min.x + placed.max.x - width).abs() <= 1,
                "horizontal centre at {label}"
            );
            assert!(
                (placed.min.y + placed.max.y - height).abs() <= 1,
                "vertical centre at {label}"
            );
        }
    }
}
