//! A wrapped paragraph of text.
//!
//! The paragraph is a leaf that the layout measures against its available
//! width. Text breaks at whitespace, and a word wider than the line breaks
//! between characters so that every character is drawn. Its height is one line
//! height per line, large enough that ascenders and descenders of neighbouring
//! lines do not overlap. Under a max-content width the text stays on one line.

use std::cell::Cell;
use std::convert::Infallible;

use taffy::{AvailableSpace, Size, Style};

use crate::color::{Color, TEXT_NORMAL};
use crate::device::AppContext;
use crate::font::{self, Font, NORMAL_STYLE, font_from_style};

use super::{Component, LaidOut};

/// A measured size and the inputs it was measured for.
#[derive(Clone, Copy)]
struct Measured {
    max_width: Option<i32>,
    dpi: u16,
    size: Size<f32>,
}

/// A paragraph of text that emits nothing.
#[derive(crate::view::component::Component)]
pub struct Text {
    #[rect]
    rect: LaidOut,
    text: String,
    font: font::Style,
    color: Color,
    style: Style,
    measured: Cell<Option<Measured>>,
}

fn line_height(font: &Font) -> i32 {
    font.line_height().max(font.ascender() - font.descender())
}

fn wrap(font: &mut Font, text: &str, max_width: Option<i32>) -> Vec<String> {
    let Some(max_width) = max_width else {
        return vec![text.to_owned()];
    };
    let max_width = max_width.max(0);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut break_at: Option<usize> = None;

    for c in text.chars() {
        let mut pending = Some(c);
        while let Some(c) = pending.take() {
            if line.is_empty() {
                line.push(c);
                if c.is_whitespace() {
                    break_at = Some(line.len());
                }
                continue;
            }
            let mut candidate = line.clone();
            candidate.push(c);
            if font.plan(&candidate, None, None).width <= max_width {
                line = candidate;
                if c.is_whitespace() {
                    break_at = Some(line.len());
                }
            } else if c.is_whitespace() {
                line.push(c);
                break_at = Some(line.len());
            } else if let Some(index) = break_at {
                let carry = line.split_off(index);
                lines.push(std::mem::take(&mut line));
                line = carry;
                break_at = None;
                pending = Some(c);
            } else {
                lines.push(std::mem::take(&mut line));
                break_at = None;
                pending = Some(c);
            }
        }
    }

    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }

    lines
}

impl Text {
    /// A paragraph in the normal font and the normal text colour.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            rect: LaidOut::default(),
            text: text.into(),
            font: NORMAL_STYLE,
            color: TEXT_NORMAL[1],
            style: Style::default(),
            measured: Cell::new(None),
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

    /// The taffy style that places the paragraph in its parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Replaces the taffy style that places the paragraph. The caller relayouts.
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

    /// The text shown by the paragraph.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The colour the text is drawn in.
    pub fn color(&self) -> Color {
        self.color
    }
}

impl Component for Text {
    type Output = Infallible;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect)))]
    fn render(&self, context: &mut AppContext) {
        let width = self.rect.width() as i32;
        if width <= 0 || self.rect.height() == 0 {
            return;
        }
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &self.font, dpi);
        let lines = wrap(font, &self.text, Some(width));
        let line_height = line_height(font);
        let ascender = font.ascender();

        for (index, line) in lines.iter().enumerate() {
            let top = self.rect.min.y + index as i32 * line_height;
            if top + line_height > self.rect.max.y {
                break;
            }
            let plan = font.plan(line.trim_end(), Some(width), None);
            font.render(fb, self.color, &plan, pt!(self.rect.min.x, top + ascender));
        }
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    /// The widest wrapped line by the number of lines times the line height. A
    /// min-content or max-content width plans the text as one line. The last
    /// measurement is reused while its inputs stay the same, since a relayout
    /// measures the paragraph again.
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
        let lines = wrap(font, &self.text, max_width);
        let widest = lines
            .iter()
            .map(|line| font.plan(line.trim_end(), None, None).width)
            .max()
            .unwrap_or(0);
        let width = match max_width {
            Some(limit) => widest.min(limit),
            None => widest,
        };
        let size = Size {
            width: width as f32,
            height: (lines.len() as i32 * line_height(font)) as f32,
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
    use taffy::{AlignItems, Dimension, JustifyContent};

    const UNBOUNDED: Size<AvailableSpace> = Size {
        width: AvailableSpace::MaxContent,
        height: AvailableSpace::MaxContent,
    };

    const UNKNOWN: Size<Option<f32>> = Size {
        width: None,
        height: None,
    };

    const TITLE: &str = "A longer Pull request title that wraps across more than two lines when the screen is narrow";

    const LONG_WORD: &str = "SupercalifragilisticexpialidociousSupercalifragilisticexpialidocious";

    const LONG_UNICODE_WORD: &str =
        "日本語のプルリクエストのとても長いタイトルでありカタカナも混ざります";

    #[derive(crate::view::component::Component)]
    struct Parent {
        #[rect]
        rect: LaidOut,
        #[child]
        text: Text,
    }

    impl Component for Parent {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                align_items: AlignItems::FLEX_START,
                justify_content: JustifyContent::FLEX_START,
                ..Style::default()
            }
        }
    }

    fn full_width() -> Style {
        Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            ..Style::default()
        }
    }

    fn natural_line_height(context: &mut AppContext) -> i32 {
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        line_height(font)
    }

    #[tokio::test]
    async fn wraps_at_whitespace_and_keeps_every_character() {
        let mut context = create_test_context().await;
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let lines = wrap(font, TITLE, Some(120));

        assert!(lines.len() > 2);
        assert_eq!(lines.concat(), TITLE);
        for line in &lines {
            assert!(
                font.plan(line.trim_end(), None, None).width <= 120,
                "{line:?}"
            );
        }
    }

    #[tokio::test]
    async fn long_words_break_between_characters() {
        let mut context = create_test_context().await;
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        for word in [LONG_WORD, LONG_UNICODE_WORD] {
            let lines = wrap(font, word, Some(120));

            assert!(lines.len() > 2, "{word:?}");
            assert_eq!(lines.concat(), word);
            for line in &lines {
                if line.chars().count() > 1 {
                    assert!(font.plan(line, None, None).width <= 120, "{line:?}");
                }
            }
        }
    }

    #[tokio::test]
    async fn trailing_whitespace_hangs_and_is_not_measured() {
        let mut context = create_test_context().await;
        let text = "abc a";
        let (word_width, limit, lines) = {
            let (_, fonts, dpi) = context.framebuffer_and_fonts();
            let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
            let word_width = font.plan("abc", None, None).width;
            let space_width = font.plan(" ", None, None).width;
            let limit = word_width + space_width.saturating_sub(1);
            let lines = wrap(font, text, Some(limit));
            (word_width, limit, lines)
        };

        assert_eq!(lines, vec!["abc ".to_owned(), "a".to_owned()]);
        assert_eq!(lines.concat(), text);

        let size = Text::new(text)
            .measure(
                &mut context,
                UNKNOWN,
                Size {
                    width: AvailableSpace::Definite(limit as f32),
                    height: AvailableSpace::MaxContent,
                },
            )
            .expect("text is measured");
        assert_eq!(size.width, word_width as f32);
    }

    #[tokio::test]
    async fn empty_text_measures_without_panicking() {
        let mut context = create_test_context().await;
        let line_height = natural_line_height(&mut context);
        let mut text = Text::new("");

        let size = text
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("text is measured");

        assert_eq!(size.width, 0.0);
        assert_eq!(size.height, line_height as f32);
        assert_eq!(text.text(), "");

        text.set_text("Hello");
        let size = text
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("text is measured");
        assert!(size.width > 0.0);
    }

    #[tokio::test]
    async fn max_content_width_is_one_line() {
        let mut context = create_test_context().await;
        let line_height = natural_line_height(&mut context);
        let text = Text::new(TITLE);
        let (_, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let natural_width = font.plan(TITLE, None, None).width;

        let size = text
            .measure(&mut context, UNKNOWN, UNBOUNDED)
            .expect("text is measured");

        assert_eq!(size.width, natural_width as f32);
        assert_eq!(size.height, line_height as f32);
    }

    #[tokio::test]
    async fn measure_stays_inside_narrow_and_wide_widths() {
        let mut context = create_test_context().await;
        let line_height = natural_line_height(&mut context);

        for content in [TITLE, LONG_WORD, LONG_UNICODE_WORD] {
            let text = Text::new(content);
            let narrow = text
                .measure(
                    &mut context,
                    UNKNOWN,
                    Size {
                        width: AvailableSpace::Definite(120.0),
                        height: AvailableSpace::MaxContent,
                    },
                )
                .expect("text is measured");
            let wide = text
                .measure(
                    &mut context,
                    UNKNOWN,
                    Size {
                        width: AvailableSpace::Definite(1200.0),
                        height: AvailableSpace::MaxContent,
                    },
                )
                .expect("text is measured");

            assert!(narrow.width <= 120.0);
            assert!(wide.width <= 1200.0);
            assert!(narrow.height > line_height as f32);
            assert!(narrow.height > wide.height);
        }
    }

    #[tokio::test]
    async fn text_stays_inside_its_parent_on_every_kobo_screen() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let bounds = Rectangle::new(Point::new(0, 0), Point::new(width, height));
            let mut parent = Parent {
                rect: LaidOut::default(),
                text: Text::new(TITLE).with_style(full_width()),
            };
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");

            let placed = *parent.text.rect();
            let label = format!("{width}x{height}");
            assert!(placed.min.x >= bounds.min.x, "left at {label}");
            assert!(placed.min.y >= bounds.min.y, "top at {label}");
            assert!(placed.max.x <= bounds.max.x, "right at {label}");
            assert!(placed.max.y <= bounds.max.y, "bottom at {label}");
        }
    }
}
