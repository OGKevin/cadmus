use super::{Bus, Event, Hub, ID_FEEDER, Id, RenderQueue, View};
use crate::color::Color;
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::framebuffer::Framebuffer as _;
use crate::geom::Rectangle;

pub struct Filler {
    id: Id,
    pub rect: Rectangle,
    children: Vec<Box<dyn View>>,
    color: Color,
}

impl Filler {
    pub fn new(rect: Rectangle, color: Color) -> Filler {
        Filler {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            color,
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Filler {}

#[async_trait::async_trait(?Send)]
impl View for Filler {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _evt, _hub, _bus, _rq, _context), fields(event = ?_evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        _evt: &Event,
        _hub: &Hub,
        _bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        false
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context), fields(rect = ?rect)))]
    fn render(&self, context: &mut AppContext, rect: Rectangle) {
        let fb = context.device.framebuffer_mut();
        if let Some(r) = self.rect.intersection(&rect) {
            fb.draw_rectangle(&r, self.color);
        }
    }

    fn render_rect(&self, rect: &Rectangle) -> Rectangle {
        rect.intersection(&self.rect).unwrap_or(self.rect)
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
