use crate::color::{BLACK, GRAY07, WHITE};
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::device::DeviceRotation as _;
use crate::font::{DISPLAY_STYLE, NORMAL_STYLE, font_from_style};
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::UpdateMode;
use crate::geom::{Point, Rectangle};
use crate::gesture::GestureEvent;
use crate::view::{Bus, Event, Hub, RenderData, RenderQueue, View};
use crate::view::{ID_FEEDER, Id};
use std::mem;
use tracing::{debug, error, info};

const MESSAGE_1: &str = "Hold you device in portrait mode\n\
                         with the Kobo logo at the bottom,\n\
                         and tap each gray corner\n\
                         in clockwise order\n\
                         starting from the top left.";
const MESSAGE_2: &str = "Tap the black corner.";
const CORNERS_COUNT: usize = 4;

pub struct RotationValues {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    mirror_x: bool,
    mirror_y: bool,
    swap_xy: bool,
    width: i32,
    height: i32,
    read_rotation: i8,
    written_rotation: i8,
    finished: bool,
    taps: Vec<Point>,
}

impl RotationValues {
    pub fn new(rect: Rectangle, rq: &mut RenderQueue, context: &mut AppContext) -> RotationValues {
        let id = ID_FEEDER.next();
        let rotation = context.display.rotation;
        let (width, height) = context.display.dims;
        let (mirror_x, mirror_y) = context.device.should_mirror_axes(rotation);
        let swap_xy = context.device.should_swap_axes(rotation);
        rq.add(RenderData::new(id, rect, UpdateMode::Full));
        RotationValues {
            id,
            rect,
            children: Vec::new(),
            mirror_x,
            mirror_y,
            swap_xy,
            width: width as i32,
            height: height as i32,
            read_rotation: context.device.framebuffer().rotation(),
            written_rotation: rotation,
            finished: false,
            taps: Vec::new(),
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for RotationValues {}

#[async_trait::async_trait(?Send)]
impl View for RotationValues {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, _bus, rq, context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        _bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(mut pt)) if !self.finished => {
                if self.mirror_x {
                    pt.x = self.width - 1 - pt.x;
                }

                if self.mirror_y {
                    pt.y = self.height - 1 - pt.y;
                }

                if self.swap_xy {
                    mem::swap(&mut pt.x, &mut pt.y);
                }

                debug!("Tap {} {:?}", pt, context.device.framebuffer().dims());

                self.taps.push(pt);
                self.finished = self.taps.len() >= 2 * CORNERS_COUNT;

                if self.taps.len() >= CORNERS_COUNT {
                    let rotation = if self.finished {
                        self.written_rotation
                    } else {
                        (self.taps.len() - CORNERS_COUNT) as i8
                    };
                    context
                        .device
                        .framebuffer_mut()
                        .set_rotation(rotation)
                        .map_err(|e| error!("Can't set rotation: {:#}.", e))
                        .ok();
                    if context.device.framebuffer().rotation() == self.read_rotation {
                        self.written_rotation = rotation;
                    }
                    self.children.clear();
                    self.rect = context.device.framebuffer().rect();
                }

                if self.finished {
                    // Infer the startup rotation and the mirroring scheme.
                    let first = self.taps[0];
                    let startup_rotation = self.taps[CORNERS_COUNT..2 * CORNERS_COUNT]
                        .iter()
                        .enumerate()
                        .min_by_key(|&(_, &pt)| first.dist2(pt))
                        .map(|(i, _)| i)
                        .unwrap();
                    let origin = self.taps[CORNERS_COUNT..2 * CORNERS_COUNT]
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, pt)| pt.x + pt.y)
                        .map(|(i, _)| i)
                        .unwrap();
                    let center = (origin + 2) % 4;
                    let next = self.taps[CORNERS_COUNT + (center + 1) % 4];
                    let polarity = 2 * ((origin + startup_rotation) as i8 % 2) - 1;
                    let dir = if next.x < next.y { polarity } else { -polarity };
                    info!("Startup rotation: {}.", startup_rotation);
                    info!("Mirroring scheme: ({}, {}).", center, dir);
                    hub.send((Event::Back).into()).ok();
                } else {
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
                }

                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let width = self.rect.width() as i32;
        let height = self.rect.height() as i32;
        let side = width.min(height) / 4;

        fb.draw_rectangle(&self.rect, WHITE);

        let step = 1 + (self.taps.len() % CORNERS_COUNT);
        let msg = format!("{} / {}", step, CORNERS_COUNT);
        let font = font_from_style(fonts, &DISPLAY_STYLE, dpi);
        let plan = font.plan(msg, None, Some(&["lnum".to_string()]));
        let dx = (width - plan.width as i32) / 2;
        let mut dy = (height - font.x_heights.1 as i32) / 3;

        font.render(fb, BLACK, &plan, self.rect.min + pt!(dx, dy));

        dy += 4 * (font.x_heights.1 as i32) / 3;
        let msg = if self.taps.len() < CORNERS_COUNT {
            MESSAGE_1
        } else {
            MESSAGE_2
        };
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);

        for line in msg.lines() {
            let plan = font.plan(line, None, None);
            let dx = (width - plan.width as i32) / 2;
            font.render(fb, BLACK, &plan, self.rect.min + pt!(dx, dy));
            dy += 3 * font.x_heights.0 as i32;
        }

        if self.taps.len() < CORNERS_COUNT {
            fb.draw_triangle(&[pt!(0, 0), pt!(side, 0), pt!(0, side)], GRAY07);
            fb.draw_triangle(
                &[
                    pt!(width - 1, 0),
                    pt!(width - 1, side),
                    pt!(width - 1 - side, 0),
                ],
                GRAY07,
            );
            fb.draw_triangle(
                &[
                    pt!(width - 1, height - 1),
                    pt!(width - 1 - side, height - 1),
                    pt!(width - 1, height - 1 - side),
                ],
                GRAY07,
            );
            fb.draw_triangle(
                &[
                    pt!(0, height - 1),
                    pt!(0, height - 1 - side),
                    pt!(side, height - 1),
                ],
                GRAY07,
            );
        } else {
            fb.draw_triangle(&[pt!(0, 0), pt!(side, 0), pt!(0, side)], BLACK);
        }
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
