use super::{Line, LineOrigin};
use crate::color::TEXT_NORMAL;
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::device::DeviceIdentity as _;
use crate::font::{FontSpec, FontStyle, FontWeight};
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::UpdateMode;
use crate::geom::{CycleDir, Dir, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
use crate::unit::mm_to_px;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderQueue, View};

pub struct CodeArea {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    data: Vec<Line>,
    font_size: f32,
    margin_width: i32,
}

impl CodeArea {
    pub fn new(rect: Rectangle, font_size: f32, margin_width: i32) -> CodeArea {
        CodeArea {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            data: Vec::new(),
            font_size,
            margin_width,
        }
    }

    pub fn append(
        &mut self,
        line: Line,
        added_lines: i32,
        screen_lines: i32,
        context: &mut AppContext,
    ) {
        let dpi = context.device.dpi();
        let spec = FontSpec {
            size: (64.0 * self.font_size) as u32,
            ..Default::default()
        };
        let font = context.fonts.monospace.configure(spec, dpi);
        let line_height = font.ascender() - font.descender();
        let margin_width_px = mm_to_px(self.margin_width as f32, dpi) as i32;
        let min_y = self.rect.min.y + margin_width_px + screen_lines * line_height;

        let rect = rect![
            self.rect.min.x + margin_width_px,
            min_y,
            self.rect.max.x - margin_width_px,
            min_y + added_lines * line_height
        ];
        self.data.push(line);
        self.render(context, rect);
        context
            .device
            .framebuffer_mut()
            .update(&rect, UpdateMode::Gui)
            .ok();
    }

    pub fn set_data(&mut self, data: Vec<Line>, context: &mut AppContext) {
        self.data = data;
        self.render(context, self.rect);
        context
            .device
            .framebuffer_mut()
            .update(&self.rect, UpdateMode::Gui)
            .ok();
    }

    pub fn update(&mut self, font_size: f32, margin_width: i32) {
        self.font_size = font_size;
        self.margin_width = margin_width;
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for CodeArea {}

#[async_trait::async_trait(?Send)]
impl View for CodeArea {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _hub, bus, _rq, _context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Swipe {
                dir, start, end, ..
            }) if self.rect.includes(start) => {
                match dir {
                    Dir::South | Dir::North => bus.push_back(Event::Scroll(start.y - end.y)),
                    Dir::West => bus.push_back(Event::Page(CycleDir::Next)),
                    Dir::East => bus.push_back(Event::Page(CycleDir::Previous)),
                }
                true
            }
            Event::Device(DeviceEvent::Button {
                code,
                status: ButtonStatus::Pressed,
                ..
            }) => {
                match code {
                    ButtonCode::Backward => bus.push_back(Event::Page(CycleDir::Previous)),
                    ButtonCode::Forward => bus.push_back(Event::Page(CycleDir::Next)),
                    _ => (),
                }
                true
            }
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                let middle_x = (self.rect.min.x + self.rect.max.x) / 2;
                if center.x < middle_x {
                    bus.push_back(Event::Page(CycleDir::Previous));
                } else {
                    bus.push_back(Event::Page(CycleDir::Next));
                }
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context), fields(rect = ?rect)))]
    fn render(&self, context: &mut AppContext, rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();

        if let Some(irect) = self.rect.intersection(&rect) {
            fb.draw_rectangle(&irect, TEXT_NORMAL[0]);
        }

        let spec = FontSpec {
            size: (64.0 * self.font_size) as u32,
            ..Default::default()
        };
        let font = fonts.monospace.configure(spec, dpi);
        let line_height = font.ascender() - font.descender();
        let char_width = font.plan(" ", None, None).width;
        let padding = mm_to_px(self.margin_width as f32, dpi) as i32;

        let mut x = self.rect.min.x + padding;
        let mut y = self.rect.min.y + padding + font.ascender();

        for line in &self.data {
            let size = (64.0 * self.font_size) as u32;
            let spec = match line.origin {
                LineOrigin::Input => FontSpec {
                    size,
                    weight: FontWeight::BOLD,
                    ..Default::default()
                },
                LineOrigin::Output => FontSpec {
                    size,
                    ..Default::default()
                },
                LineOrigin::Error => FontSpec {
                    size,
                    style: FontStyle::Italic,
                    ..Default::default()
                },
            };
            let font = fonts.monospace.configure(spec, dpi);

            for c in line.content.chars() {
                if x > self.rect.max.x - padding - char_width {
                    y += line_height;
                    x = self.rect.min.x + padding;
                }
                if y >= rect.min.y {
                    let plan = font.plan(&c.to_string(), None, None);
                    font.render(fb, TEXT_NORMAL[1], &plan, pt!(x, y));
                }
                x += char_width;
            }

            y += line_height;
            x = self.rect.min.x + padding;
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
