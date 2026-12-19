use super::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View, ViewId};
use crate::color::{BLACK, WHITE};
use crate::device::{AppContext, DeviceIdentity};
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;
use chrono::{DateTime, Local};

pub struct Clock {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    format: String,
    time: DateTime<Local>,
}

impl Clock {
    pub fn new(rect: &mut Rectangle, context: &mut AppContext) -> Clock {
        let time = Local::now();
        let format = context.settings.time_format.clone();
        let font = font_from_style(&mut context.fonts, &NORMAL_STYLE, context.device.dpi());
        let width = font
            .plan(&time.format(&format).to_string(), None, None)
            .width
            + font.em() as i32;
        rect.min.x = rect.max.x - width;
        Clock {
            id: ID_FEEDER.next(),
            rect: *rect,
            children: Vec::new(),
            format,
            time,
        }
    }

    pub fn update(&mut self, rq: &mut RenderQueue) {
        self.time = Local::now();
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Clock {}

#[async_trait::async_trait(?Send)]
impl View for Clock {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _hub, bus, rq, _context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::ClockTick => {
                self.update(rq);
                true
            }
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                bus.push_back(Event::ToggleNear(ViewId::ClockMenu, self.rect));
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _rect, context), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let plan = font.plan(&self.time.format(&self.format).to_string(), None, None);
        let dx = (self.rect.width() as i32 - plan.width) / 2;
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
