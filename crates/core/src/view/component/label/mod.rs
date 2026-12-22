//! A line of text.
//!
//! The label is a leaf that the layout measures. Its box is as wide as the
//! planned text and as tall as the font's x-height, and the text is drawn with
//! its baseline on the bottom edge of the box. Placing the box therefore places
//! the x-height band of the text: centring the box centres the lower-case
//! letters. Ascenders and descenders overflow the box.

use std::cell::Cell;
use std::convert::Infallible;

use taffy::{AvailableSpace, Size, Style};

use crate::color::{Color, TEXT_NORMAL};
use crate::device::AppContext;
use crate::font::{self, NORMAL_STYLE, font_from_style};

use super::{Component, LaidOut};

/// A measured size, and the dpi and width limit it was measured for.
#[derive(Clone, Copy)]
struct Measured {
    max_width: Option<i32>,
    dpi: u16,
    size: Size<f32>,
}

impl Measured {
    /// Whether shaping at `dpi` under `max_width` would give this size again.
    ///
    /// [`font::Font::plan`] shapes the whole text and then pops glyphs until
    /// the width fits the limit. Every narrower width it passes on the way to
    /// the result is still wider than the limit used, so any limit from the
    /// resulting width up to that one stops at the same glyph. A measurement
    /// without a limit has no upper end to that range. The range is empty when
    /// the result is wider than its limit, which leaves only the exact limit.
    fn answers(&self, dpi: u16, max_width: Option<i32>) -> bool {
        self.dpi == dpi
            && (self.max_width == max_width
                || max_width.is_some_and(|width| {
                    width >= self.size.width as i32
                        && self.max_width.is_none_or(|limit| width <= limit)
                }))
    }
}

/// A line of text that emits nothing.
#[derive(crate::view::component::Component)]
pub struct Label {
    #[rect]
    rect: LaidOut,
    text: String,
    font: font::Style,
    color: Color,
    style: Style,
    natural: Cell<Option<Measured>>,
    cropped: Cell<Option<Measured>>,
}

impl Label {
    /// A label in the normal font and the normal text colour.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            rect: LaidOut::default(),
            text: text.into(),
            font: NORMAL_STYLE,
            color: TEXT_NORMAL[1],
            style: Style::default(),
            natural: Cell::new(None),
            cropped: Cell::new(None),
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
        self.natural.set(None);
        self.cropped.set(None);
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

    /// The measurement held in `slot` if it [answers](Measured::answers) these
    /// inputs. Otherwise the text is shaped and `slot` takes the result.
    fn measurement(
        &self,
        slot: &Cell<Option<Measured>>,
        fonts: &mut font::Fonts,
        dpi: u16,
        max_width: Option<i32>,
    ) -> Measured {
        if let Some(measured) = slot.get()
            && measured.answers(dpi, max_width)
        {
            return measured;
        }

        let font = font_from_style(fonts, &self.font, dpi);
        let plan = font.plan(&self.text, max_width, None);
        let measured = Measured {
            max_width,
            dpi,
            size: Size {
                width: plan.width as f32,
                height: font.x_heights.0 as f32,
            },
        };
        slot.set(Some(measured));
        measured
    }
}

impl Component for Label {
    type Output = Infallible;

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
    /// text without a limit. A relayout measures the label again, at several
    /// widths in turn, so both the natural measurement and the last cropped one
    /// are kept and reused wherever they hold.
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

        let natural = self.measurement(&self.natural, fonts, dpi, None);
        if natural.answers(dpi, max_width) {
            return Some(natural.size);
        }

        Some(self.measurement(&self.cropped, fonts, dpi, max_width).size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, KOBO_SCREENS};
    use taffy::prelude::{auto, length};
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
        label: Label,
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

    fn natural(context: &mut AppContext, text: &str) -> (i32, u32) {
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        (font.plan(text, None, None).width, font.x_heights.0)
    }

    #[tokio::test]
    async fn measure_is_the_planned_width_by_the_x_height() {
        let mut context = create_test_context().await;
        let label = Label::new("Hello");
        let (width, x_height) = natural(&mut context, "Hello");

        let size = label
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("a label is measured");

        assert_eq!((size.width, size.height), (width as f32, x_height as f32));
    }

    #[tokio::test]
    async fn measure_plans_the_text_at_the_definite_available_width() {
        let mut context = create_test_context().await;
        let label = Label::new("A fairly long line of text that cannot fit");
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
        let mut label = Label::new("a");
        let first = label.measure(&mut context, UNKNOWN, UNBOUNDED).unwrap();
        assert!(label.natural.get().is_some());
        let narrow = Size {
            width: AvailableSpace::Definite(1.0),
            height: AvailableSpace::MaxContent,
        };
        label.measure(&mut context, UNKNOWN, narrow).unwrap();
        assert!(label.cropped.get().is_some());

        label.set_text("a much longer text");
        assert!(label.natural.get().is_none());
        assert!(label.cropped.get().is_none());

        let second = label.measure(&mut context, UNKNOWN, UNBOUNDED).unwrap();
        assert!(second.width > first.width);
        assert_eq!(second.height, first.height);
    }

    fn size_at(label: &Label, context: &mut AppContext, limit: Option<i32>) -> Size<f32> {
        let available = Size {
            width: limit.map_or(AvailableSpace::MaxContent, |width| {
                AvailableSpace::Definite(width as f32)
            }),
            height: AvailableSpace::MaxContent,
        };
        label
            .measure(context, UNKNOWN, available)
            .expect("a label is measured")
    }

    #[tokio::test]
    async fn a_reused_measurement_matches_a_fresh_one_at_every_limit() {
        let mut context = create_test_context().await;
        for text in [
            "i",
            "A fairly long line of text that cannot fit",
            "AVATAR To Wa",
            "Ünïcødé żółć Ærø",
        ] {
            let (natural_width, _) = natural(&mut context, text);
            let fresh: Vec<_> = (0..=natural_width + 20)
                .map(|width| size_at(&Label::new(text), &mut context, Some(width)))
                .collect();
            let unlimited = size_at(&Label::new(text), &mut context, None);

            let count = fresh.len();
            let ascending = 0..count;
            let descending = (0..count).rev();
            let interleaved = (0..count).flat_map(|i| [i, count - 1 - i]);
            let label = Label::new(text);
            for (step, width) in ascending.chain(descending).chain(interleaved).enumerate() {
                assert_eq!(
                    size_at(&label, &mut context, Some(width as i32)),
                    fresh[width],
                    "{text:?} at {width}"
                );
                if step % 7 == 0 {
                    assert_eq!(
                        size_at(&label, &mut context, None),
                        unlimited,
                        "{text:?} unlimited"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn a_dpi_change_measures_again() {
        let mut context = create_test_context().await;
        let label = Label::new("A fairly long line of text");
        let limit = natural(&mut context, label.text()).0 / 2;
        let before = [None, Some(limit)].map(|limit| size_at(&label, &mut context, limit));

        let (_, _, dpi) = context.framebuffer_and_fonts();
        context.device.set_dpi(dpi * 2);

        for (limit, before) in [None, Some(limit)].into_iter().zip(before) {
            let after = size_at(&label, &mut context, limit);
            let fresh = size_at(&Label::new(label.text()), &mut context, limit);
            assert_ne!(after, before, "at {limit:?}");
            assert_eq!(after, fresh, "at {limit:?}");
        }
    }

    #[tokio::test]
    async fn an_unchanged_label_is_not_reshaped_by_a_relayout() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let text = "A fairly long line of text";
        let (text_width, _) = natural(&mut context, text);
        for (case, width) in [("fitting", text_width * 2), ("cropped", text_width / 2)] {
            let bounds = Rectangle::new(Point::new(0, 0), Point::new(width, 200));
            let mut parent = Parent {
                rect: LaidOut::default(),
                label: Label::new(text).with_style(Style {
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Style::default()
                }),
            };
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");
            let placed = *parent.label.rect();
            assert_eq!(
                (placed.width() as i32) < text_width,
                width < text_width,
                "{case} fixture"
            );

            parent.label.text = String::from("i");
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");

            assert_eq!(*parent.label.rect(), placed, "{case} label was reshaped");
        }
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
