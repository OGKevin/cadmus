use crate::color::{BLACK, WHITE};
use crate::device::AppContext;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View, ViewId};

pub struct LibraryLabel {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    name: String,
    count: usize,
    filter: bool,
}

impl LibraryLabel {
    pub fn new(rect: Rectangle, name: &str, count: usize, filter: bool) -> LibraryLabel {
        LibraryLabel {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            name: name.to_string(),
            count,
            filter,
        }
    }

    pub fn update(&mut self, name: &str, count: usize, filter: bool, rq: &mut RenderQueue) {
        let mut render = false;
        if self.name != name {
            self.name = name.to_string();
            render = true;
        }
        if self.count != count {
            self.count = count;
            render = true;
        }
        if self.filter != filter {
            self.filter = filter;
            render = true;
        }
        if render {
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }
    }

    fn text(&self) -> String {
        if self.filter {
            crate::fl!(
                "library-label-matches",
                name = self.name.as_str(),
                count = self.count
            )
        } else {
            crate::fl!(
                "library-label-books",
                name = self.name.as_str(),
                count = self.count
            )
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for LibraryLabel {}

#[async_trait::async_trait(?Send)]
impl View for LibraryLabel {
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
                bus.push_back(Event::ToggleNear(ViewId::LibraryMenu, self.rect));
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
        let plan = font.plan(&self.text(), Some(max_width), None);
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
    fn books_pluralize() {
        for (count, expected) in [
            (0, "Name (No books)"),
            (1, "Name (1 book)"),
            (12, "Name (12 books)"),
        ] {
            let label = LibraryLabel::new(Rectangle::default(), "Name", count, false);
            let text = label.text();
            assert_eq!(
                text,
                crate::fl!("library-label-books", name = "Name", count = count)
            );
            assert_eq!(strip_isolation(&text), expected);
        }
    }

    #[test]
    fn matches_pluralize() {
        for (count, expected) in [
            (0, "Name (No matches)"),
            (1, "Name (1 match)"),
            (3, "Name (3 matches)"),
        ] {
            let label = LibraryLabel::new(Rectangle::default(), "Name", count, true);
            let text = label.text();
            assert_eq!(
                text,
                crate::fl!("library-label-matches", name = "Name", count = count)
            );
            assert_eq!(strip_isolation(&text), expected);
        }
    }
}
