use crate::color::TEXT_NORMAL;
use crate::device::AppContext;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View};

pub struct ResultsLabel {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    count: usize,
    completed: bool,
}

impl ResultsLabel {
    pub fn new(rect: Rectangle, count: usize, completed: bool) -> ResultsLabel {
        ResultsLabel {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            count,
            completed,
        }
    }

    pub fn update(&mut self, count: usize, rq: &mut RenderQueue) {
        self.count = count;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }

    fn text(&self) -> String {
        let qualifier = if self.count != 1 { "results" } else { "result" };

        if self.count == 0 {
            format!("No {}", qualifier)
        } else {
            format!("{} {}", self.count, qualifier)
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for ResultsLabel {}

#[async_trait::async_trait(?Send)]
impl View for ResultsLabel {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        skip(self, _hub, _bus, rq, _context),
        fields(event = ?evt),
        ret(level=tracing::Level::TRACE)
    ))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        _bus: &mut Bus,
        rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::EndOfSearch => {
                self.completed = true;
                rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
                false
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _rect, context), fields(rect = ?_rect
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
        fb.draw_rectangle(&self.rect, TEXT_NORMAL[0]);
        let color = if self.completed {
            TEXT_NORMAL[1]
        } else {
            TEXT_NORMAL[2]
        };
        font.render(fb, color, &plan, pt);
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
