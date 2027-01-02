use super::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, ToggleEvent, View, ViewId};
use crate::color::{BLACK, WHITE};
use crate::device::AppContext;
use crate::document::BYTES_PER_PAGE;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;

pub struct PageLabel {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    current_page: usize,
    pages_count: usize,
    synthetic: bool,
}

impl PageLabel {
    pub fn new(
        rect: Rectangle,
        current_page: usize,
        pages_count: usize,
        synthetic: bool,
    ) -> PageLabel {
        PageLabel {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            current_page,
            pages_count,
            synthetic,
        }
    }

    pub fn update(&mut self, current_page: usize, pages_count: usize, rq: &mut RenderQueue) {
        let mut render = false;
        if self.current_page != current_page {
            self.current_page = current_page;
            render = true;
        }
        if self.pages_count != pages_count {
            self.pages_count = pages_count;
            render = true;
        }
        if render {
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }
    }

    pub fn text(&self, size: u8) -> String {
        if self.pages_count == 0 {
            return crate::fl!("page-label-none");
        }
        let (current_page, pages_count, precision) = if self.synthetic {
            (
                self.current_page as f64 / BYTES_PER_PAGE,
                self.pages_count as f64 / BYTES_PER_PAGE,
                1,
            )
        } else {
            (self.current_page as f64 + 1.0, self.pages_count as f64, 0)
        };
        let percent = 100.0 * self.current_page as f32 / self.pages_count as f32;
        match size {
            0 => crate::fl!(
                "page-label-full",
                current = format!("{current_page:.precision$}"),
                total = format!("{pages_count:.precision$}"),
                percent = format!("{percent:.1}")
            ),
            1 => crate::fl!(
                "page-label-short",
                current = format!("{current_page:.precision$}"),
                total = format!("{pages_count:.precision$}"),
                percent = format!("{percent:.1}")
            ),
            2 => format!(
                "{1:.0$}/{2:.0$} ({3:.1}%)",
                precision, current_page, pages_count, percent
            ),
            3 => format!("{1:.0$} ({2:.1}%)", precision, current_page, percent),
            _ => format!("{:.1}%", percent),
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for PageLabel {}

#[async_trait::async_trait(?Send)]
impl View for PageLabel {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        skip(self, _hub, bus, _rq, _context),
        fields(event = ?evt),
        ret(level=tracing::Level::TRACE)
    ))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                bus.push_back(Event::Toggle(ToggleEvent::View(ViewId::GoToPage)));
                true
            }
            Event::Gesture(GestureEvent::HoldFingerShort(center, ..))
                if self.rect.includes(center) =>
            {
                bus.push_back(Event::ToggleNear(ViewId::PageMenu, self.rect));
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let padding = font.em() as i32 / 2;
        let max_width = self.rect.width().saturating_sub(2 * padding as u32) as i32;
        let mut plan = font.plan(&self.text(0), None, None);
        for size in 1..=4 {
            if plan.width <= max_width {
                break;
            }
            plan = font.plan(&self.text(size), None, None);
        }
        font.crop_right(&mut plan, max_width);
        let dx = padding + (max_width - plan.width) / 2;
        let dy = (self.rect.height() as i32 - font.x_heights.0 as i32) / 2;
        let pt = pt!(self.rect.min.x + dx, self.rect.max.y - dy);
        fb.draw_rectangle(&self.rect, WHITE);
        font.render(fb, BLACK, &plan, pt);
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

    fn strip_isolation(text: &str) -> String {
        text.chars()
            .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
            .collect()
    }

    #[test]
    fn no_pages() {
        let label = PageLabel::new(Rectangle::default(), 0, 0, false);
        for size in 0..=4 {
            assert_eq!(label.text(size), crate::fl!("page-label-none"));
            assert_eq!(strip_isolation(&label.text(size)), "No pages");
        }
    }

    #[test]
    fn full_and_short_normal() {
        let label = PageLabel::new(Rectangle::default(), 2, 10, false);
        let full = label.text(0);
        assert_eq!(
            full,
            crate::fl!(
                "page-label-full",
                current = "3",
                total = "10",
                percent = "20.0"
            )
        );
        assert_eq!(strip_isolation(&full), "Page 3 of 10 (20.0%)");

        let short = label.text(1);
        assert_eq!(
            short,
            crate::fl!(
                "page-label-short",
                current = "3",
                total = "10",
                percent = "20.0"
            )
        );
        assert_eq!(strip_isolation(&short), "P. 3 of 10 (20.0%)");
    }

    #[test]
    fn full_and_short_synthetic() {
        let label = PageLabel::new(
            Rectangle::default(),
            BYTES_PER_PAGE as usize,
            2 * BYTES_PER_PAGE as usize,
            true,
        );
        let full = label.text(0);
        assert_eq!(
            full,
            crate::fl!(
                "page-label-full",
                current = "1.0",
                total = "2.0",
                percent = "50.0"
            )
        );
        assert_eq!(strip_isolation(&full), "Page 1.0 of 2.0 (50.0%)");

        let short = label.text(1);
        assert_eq!(
            short,
            crate::fl!(
                "page-label-short",
                current = "1.0",
                total = "2.0",
                percent = "50.0"
            )
        );
        assert_eq!(strip_isolation(&short), "P. 1.0 of 2.0 (50.0%)");
    }
}
