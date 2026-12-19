use super::{Align, Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View, ViewId};
use crate::color::{Color, TEXT_INVERTED_HARD, TEXT_NORMAL};
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::device::{DeviceIdentity, DevicePaths};
use crate::document::pdf::PdfOpener;
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::{Pixmap, UpdateMode};
use crate::geom::{CornerSpec, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{DeviceEvent, FingerStatus};
use crate::unit::scale_by_dpi_raw;
use lazy_static::lazy_static;
use rustc_hash::FxHashMap;

const ICON_SCALE: f32 = 1.0 / 32.0;

type IconCacheKey = (String, u16, std::path::PathBuf);

lazy_static! {
    static ref ICONS_CACHE: std::sync::Mutex<FxHashMap<IconCacheKey, Pixmap>> =
        std::sync::Mutex::new(FxHashMap::default());
}

#[cfg_attr(feature = "tracing", tracing::instrument())]
pub fn load_icon_pixmap(name: &str, dpi: u16, install_dir: &std::path::Path) -> Option<Pixmap> {
    if name.is_empty() {
        return None;
    }

    let key: IconCacheKey = (name.to_string(), dpi, install_dir.to_path_buf());
    {
        let cache = ICONS_CACHE.lock().ok()?;
        if let Some(pixmap) = cache.get(&key) {
            return Some(pixmap.clone());
        }
    }

    let scale = scale_by_dpi_raw(ICON_SCALE, dpi);
    #[cfg(test)]
    let dir = std::path::Path::new(
        &std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for tests."),
    )
    .join("icons");
    #[cfg(not(test))]
    let dir = install_dir.join("icons");
    let path = dir.join(format!("{}.svg", name));
    let doc = PdfOpener::new().and_then(|o| o.open(&path).ok())?;
    let pixmap = doc.page(0).and_then(|p| p.pixmap(scale, 1))?;

    let mut cache = ICONS_CACHE.lock().ok()?;
    cache.insert(key, pixmap.clone());
    Some(pixmap)
}

pub struct Icon {
    id: Id,
    pub rect: Rectangle,
    children: Vec<Box<dyn View>>,
    pub name: String,
    background: Color,
    align: Align,
    corners: Option<CornerSpec>,
    event: Event,
    pub active: bool,
}

impl Icon {
    // TODO(OGKevin): This shall be refactored so that you don't pass a magic string
    //                but rather an enum with the icon name.
    pub fn new(name: &str, rect: Rectangle, event: Event) -> Icon {
        Icon {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            name: name.to_string(),
            background: TEXT_NORMAL[0],
            align: Align::Center,
            corners: None,
            event,
            active: false,
        }
    }

    pub fn background(mut self, background: Color) -> Icon {
        self.background = background;
        self
    }

    pub fn align(mut self, align: Align) -> Icon {
        self.align = align;
        self
    }

    pub fn corners(mut self, corners: Option<CornerSpec>) -> Icon {
        self.corners = corners;
        self
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Icon {}

#[async_trait::async_trait(?Send)]
impl View for Icon {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, _context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Device(DeviceEvent::Finger {
                status, position, ..
            }) => match status {
                FingerStatus::Down if self.rect.includes(position) => {
                    self.active = true;
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Fast));
                    true
                }
                FingerStatus::Up if self.active => {
                    self.active = false;
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
                    true
                }
                _ => false,
            },
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                bus.push_back(self.event.clone());
                true
            }
            Event::Gesture(GestureEvent::HoldFingerShort(center, ..))
                if self.rect.includes(center) =>
            {
                match self.event {
                    Event::Page(dir) => bus.push_back(Event::Chapter(dir)),
                    Event::Show(ViewId::Frontlight) => {
                        hub.send((Event::ToggleFrontlight).into()).ok();
                    }
                    Event::Show(ViewId::MarginCropper) => {
                        bus.push_back(Event::ToggleNear(ViewId::MarginCropperMenu, self.rect));
                    }
                    Event::History(dir, false) => {
                        bus.push_back(Event::History(dir, true));
                    }
                    _ => (),
                }
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let dpi = context.device.dpi();
        let install_dir = context.device.install_dir();
        let fb = context.device.framebuffer_mut();
        let scheme = if self.active {
            TEXT_INVERTED_HARD
        } else {
            TEXT_NORMAL
        };

        let pixmap = load_icon_pixmap(&self.name, dpi, &install_dir).unwrap();
        let dx = self
            .align
            .offset(pixmap.width as i32, self.rect.width() as i32);
        let dy = (self.rect.height() as i32 - pixmap.height as i32) / 2;
        let pt = self.rect.min + pt!(dx, dy);

        let background = if self.active {
            scheme[0]
        } else {
            self.background
        };

        if let Some(ref cs) = self.corners {
            fb.draw_rounded_rectangle(&self.rect, cs, background);
        } else {
            fb.draw_rectangle(&self.rect, background);
        }

        fb.draw_blended_pixmap(&pixmap, pt, scheme[1]);
    }

    fn resize(
        &mut self,
        rect: Rectangle,
        _hub: &Hub,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) {
        if let Event::ToggleNear(_, ref mut event_rect) = self.event {
            *event_rect = rect;
        }
        self.rect = rect;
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
