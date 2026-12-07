use crate::color::WHITE;
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::{Pixmap, UpdateMode};
use crate::geom::Rectangle;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View};

pub struct Image {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    pixmap: Pixmap,
}

impl Image {
    pub fn new(rect: Rectangle, pixmap: Pixmap) -> Image {
        Image {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            pixmap,
        }
    }

    pub fn update(&mut self, pixmap: Pixmap, rq: &mut RenderQueue) {
        self.pixmap = pixmap;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Image {}

#[async_trait::async_trait(?Send)]
impl View for Image {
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
        let x0 = self.rect.min.x + (self.rect.width() - self.pixmap.width) as i32 / 2;
        let y0 = self.rect.min.y + (self.rect.height() - self.pixmap.height) as i32 / 2;
        let x1 = x0 + self.pixmap.width as i32;
        let y1 = y0 + self.pixmap.height as i32;
        if let Some(r) = rect![self.rect.min, pt!(x1, y0)].intersection(&rect) {
            fb.draw_rectangle(&r, WHITE);
        }
        if let Some(r) = rect![self.rect.min.x, y0, x0, self.rect.max.y].intersection(&rect) {
            fb.draw_rectangle(&r, WHITE);
        }
        if let Some(r) = rect![pt!(x0, y1), self.rect.max].intersection(&rect) {
            fb.draw_rectangle(&r, WHITE);
        }
        if let Some(r) = rect![x1, self.rect.min.y, self.rect.max.x, y1].intersection(&rect) {
            fb.draw_rectangle(&r, WHITE);
        }
        if let Some(r) = rect![x0, y0, x1, y1].intersection(&rect) {
            let frame = r - pt!(x0, y0);
            fb.draw_framed_pixmap(&self.pixmap, &frame, r.min);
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
