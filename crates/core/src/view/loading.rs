//! Generic full-screen loading view.
//!
//! Draws a message centred on the display in the display font, with an
//! optional second line below it in the normal font. Used by the startup
//! screen and the Companion starting screen. The drawing is static: there is
//! no animation.

use super::{Bus, Event, Hub, ID_FEEDER, Id, RenderQueue, View};
use crate::color::TEXT_NORMAL;
use crate::device::{AppContext, AppDevice, DeviceHardware, DeviceIdentity};
use crate::font::{DISPLAY_FONT_SIZE, DISPLAY_STYLE, Fonts, NORMAL_STYLE, font_from_style};
use crate::framebuffer::{Framebuffer, UpdateMode};
use crate::geom::Rectangle;

/// Full-screen view showing `text`, and `subtext` below it when present.
///
/// The view swallows every event so nothing reaches the views below it.
pub struct LoadingView {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    text: String,
    subtext: Option<String>,
}

impl LoadingView {
    /// Builds a loading view covering `rect`.
    pub fn new(rect: Rectangle, text: impl Into<String>, subtext: Option<String>) -> LoadingView {
        LoadingView {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            text: text.into(),
            subtext,
        }
    }

    /// Draws a loading screen straight into the framebuffer and refreshes the
    /// whole display, for use before the main loop runs.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(device, fonts)))]
    pub fn show(
        device: &mut AppDevice,
        fonts: &mut Fonts,
        text: &str,
        subtext: Option<&str>,
    ) -> anyhow::Result<()> {
        let rect = device.framebuffer().rect();
        let dpi = device.dpi();
        Self::draw(device.framebuffer_mut(), fonts, dpi, &rect, text, subtext);
        device.framebuffer_mut().update(&rect, UpdateMode::Full)?;
        Ok(())
    }

    /// Clears `rect` and draws `text` centred in the display font, shrunk to
    /// fit the width, with `subtext` centred below it in the normal font.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(fb, fonts, dpi)))]
    pub fn draw(
        fb: &mut dyn Framebuffer,
        fonts: &mut Fonts,
        dpi: u16,
        rect: &Rectangle,
        text: &str,
        subtext: Option<&str>,
    ) {
        let scheme = TEXT_NORMAL;

        fb.draw_rectangle(rect, scheme[0]);

        let mut font = font_from_style(fonts, &DISPLAY_STYLE.with_size(DISPLAY_FONT_SIZE / 2), dpi);
        let padding = font.em() as i32;
        let max_width = rect.width() as i32 - 3 * padding;

        let mut plan = font.plan(text, None, None);

        if plan.width > max_width {
            let scale = max_width as f32 / plan.width as f32;
            let size = (scale * (DISPLAY_FONT_SIZE / 2) as f32) as u32;
            font = font_from_style(fonts, &DISPLAY_STYLE.with_size(size), dpi);
            plan = font.plan(text, None, None);
        }

        let dx = (rect.width() as i32 - plan.width) / 2;
        let dy = (rect.height() as i32 - font.ascender()) / 2;
        let text_descent = -font.descender();

        font.render(fb, scheme[1], &plan, pt!(rect.min.x + dx, rect.min.y + dy));

        let Some(subtext) = subtext else {
            return;
        };

        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let sub_plan = font.plan(subtext, None, None);
        let sub_dx = (rect.width() as i32 - sub_plan.width) / 2;
        let sub_dy = dy + text_descent + font.ascender();

        font.render(
            fb,
            scheme[1],
            &sub_plan,
            pt!(rect.min.x + sub_dx, rect.min.y + sub_dy),
        );
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for LoadingView {}

#[async_trait::async_trait(?Send)]
impl View for LoadingView {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _hub, _bus, _rq, _context), fields(event = ?_evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        _evt: &Event,
        _hub: &Hub,
        _bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        true
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context)))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        Self::draw(
            fb,
            fonts,
            dpi,
            &self.rect,
            &self.text,
            self.subtext.as_deref(),
        );
    }

    fn might_rotate(&self) -> bool {
        false
    }

    fn rect(&self) -> &Rectangle {
        &self.rect
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        &mut self.rect
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        &self.children
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        &mut self.children
    }

    fn id(&self) -> Id {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::TEXT_NORMAL;
    use crate::context::test_helpers::create_test_context;
    use crate::framebuffer::Pixmap;

    fn dark_pixels(pixmap: &Pixmap) -> usize {
        pixmap
            .data()
            .iter()
            .filter(|&&p| p != TEXT_NORMAL[0].gray())
            .count()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn renders_with_and_without_subtext() {
        let mut context = create_test_context().await;
        let (width, height) = context.display.dims;
        let rect = rect![0, 0, width as i32, height as i32];

        for subtext in [None, Some("Please wait".to_string())] {
            let view = LoadingView::new(rect, "Loading", subtext);
            view.render(&mut context, rect);
            assert_eq!(*view.rect(), rect);
            assert!(view.children().is_empty());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn static_draw_paints_the_text_and_the_subtext_below_it() {
        let mut context = create_test_context().await;
        let (width, height) = context.display.dims;
        let dpi = context.device.dpi();
        let rect = rect![0, 0, width as i32, height as i32];

        let mut plain = Pixmap::new(width, height, 1);
        LoadingView::draw(&mut plain, &mut context.fonts, dpi, &rect, "Loading", None);
        let mut with_sub = Pixmap::new(width, height, 1);
        LoadingView::draw(
            &mut with_sub,
            &mut context.fonts,
            dpi,
            &rect,
            "Loading",
            Some("Please wait"),
        );

        assert!(dark_pixels(&plain) > 0, "the text is drawn");
        assert!(
            dark_pixels(&with_sub) > dark_pixels(&plain),
            "the subtext adds pixels"
        );

        let row = width as usize;
        let last_dark_row = |pixmap: &Pixmap| {
            pixmap
                .data()
                .chunks(row)
                .rposition(|line| line.iter().any(|&p| p != TEXT_NORMAL[0].gray()))
                .expect("dark row")
        };
        assert!(
            last_dark_row(&with_sub) > last_dark_row(&plain),
            "the subtext sits below the text"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn swallows_every_event() {
        let mut context = create_test_context().await;
        let (width, height) = context.display.dims;
        let rect = rect![0, 0, width as i32, height as i32];
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = std::collections::VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = LoadingView::new(rect, "Loading", None);

        let event = Event::Gesture(crate::gesture::GestureEvent::Tap(pt!(10, 10)));
        assert!(
            crate::view::handle_event(&mut view, &event, &hub, &mut bus, &mut rq, &mut context)
                .await
        );
        assert!(bus.is_empty());
    }
}
