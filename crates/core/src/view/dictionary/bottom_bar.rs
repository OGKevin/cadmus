use crate::color::WHITE;
use crate::device::AppContext;
use crate::framebuffer::UpdateMode;
use crate::geom::{CycleDir, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::DeviceEvent;
use crate::view::filler::Filler;
use crate::view::icon::Icon;
use crate::view::label::Label;
use crate::view::{Align, Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View, ViewId};

pub struct BottomBar {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    has_prev: bool,
    has_next: bool,
}

impl BottomBar {
    pub fn new(rect: Rectangle, name: &str, has_prev: bool, has_next: bool) -> BottomBar {
        let id = ID_FEEDER.next();
        let mut children = Vec::new();
        let side = rect.height() as i32;

        let prev_rect = rect![rect.min, rect.min + side];

        if has_prev {
            let prev_icon = Icon::new("arrow-left", prev_rect, Event::Page(CycleDir::Previous));
            children.push(Box::new(prev_icon) as Box<dyn View>);
        } else {
            let prev_filler = Filler::new(prev_rect, WHITE);
            children.push(Box::new(prev_filler) as Box<dyn View>);
        }

        let name_rect = rect![
            pt!(rect.min.x + side, rect.min.y),
            pt!(rect.max.x - side, rect.max.y)
        ];
        let name_label = Label::new(name_rect, name.to_string(), Align::Center)
            .event(Some(Event::ToggleNear(ViewId::SearchTargetMenu, name_rect)))
            .hold_event(Some(Event::EditLanguages));
        children.push(Box::new(name_label) as Box<dyn View>);

        let next_rect = rect![rect.max - side, rect.max];

        if has_next {
            let next_icon = Icon::new(
                "arrow-right",
                rect![rect.max - side, rect.max],
                Event::Page(CycleDir::Next),
            );
            children.push(Box::new(next_icon) as Box<dyn View>);
        } else {
            let next_filler = Filler::new(next_rect, WHITE);
            children.push(Box::new(next_filler) as Box<dyn View>);
        }

        BottomBar {
            id,
            rect,
            children,
            has_prev,
            has_next,
        }
    }

    pub fn update_icons(&mut self, has_prev: bool, has_next: bool, rq: &mut RenderQueue) {
        if self.has_prev != has_prev {
            let index = 0;
            let prev_rect = *self.child(index).rect();
            if has_prev {
                let prev_icon = Icon::new("arrow-left", prev_rect, Event::Page(CycleDir::Previous));
                self.children[index] = Box::new(prev_icon) as Box<dyn View>;
            } else {
                let prev_filler = Filler::new(prev_rect, WHITE);
                self.children[index] = Box::new(prev_filler) as Box<dyn View>;
            }
            self.has_prev = has_prev;
            rq.add(RenderData::new(self.id, prev_rect, UpdateMode::Gui));
        }

        if self.has_next != has_next {
            let index = self.len() - 1;
            let next_rect = *self.child(index).rect();
            if has_next {
                let next_icon = Icon::new("arrow-right", next_rect, Event::Page(CycleDir::Next));
                self.children[index] = Box::new(next_icon) as Box<dyn View>;
            } else {
                let next_filler = Filler::new(next_rect, WHITE);
                self.children[index] = Box::new(next_filler) as Box<dyn View>;
            }
            self.has_next = has_next;
            rq.add(RenderData::new(self.id, next_rect, UpdateMode::Gui));
        }
    }

    pub fn update_name(&mut self, text: &str, rq: &mut RenderQueue) {
        let name_label = self.child_mut(1).downcast_mut::<Label>().unwrap();
        name_label.update(text, rq);
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for BottomBar {}

#[async_trait::async_trait(?Send)]
impl View for BottomBar {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        skip(self, _hub, _bus, _rq, _context),
        fields(event = ?evt),
        ret(level=tracing::Level::TRACE)
    ))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        _bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(center))
            | Event::Gesture(GestureEvent::HoldFingerShort(center, ..))
                if self.rect.includes(center) =>
            {
                true
            }
            Event::Device(DeviceEvent::Finger { position, .. }) if self.rect.includes(position) => {
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _rect, _context), fields(rect = ?_rect
    )))]
    fn render(&self, _context: &mut AppContext, _rect: Rectangle) {}

    fn resize(
        &mut self,
        rect: Rectangle,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        let side = rect.height() as i32;
        let prev_rect = rect![rect.min, rect.min + side];
        self.children[0].resize(prev_rect, hub, rq, context);
        let name_rect = rect![
            pt!(rect.min.x + side, rect.min.y),
            pt!(rect.max.x - side, rect.max.y)
        ];
        self.children[1].resize(name_rect, hub, rq, context);
        let next_rect = rect![rect.max - side, rect.max];
        self.children[2].resize(next_rect, hub, rq, context);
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
