use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::device::battery::Battery as _;
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;
use crate::input::DeviceEvent;
use crate::view::battery::Battery;
use crate::view::clock::Clock;
use crate::view::icon::Icon;
use crate::view::label::Label;
use crate::view::{Align, Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View, ViewId};

/// Defines the behavior and appearance of the left icon in the top bar
#[derive(Debug, Clone)]
pub enum TopBarVariant {
    /// Shows a back arrow icon and emits Event::Back when clicked
    Back,
    /// Shows a cancel/close icon and emits the specified event when clicked
    Cancel(Event),
    /// Shows a search icon and emits the specified event when clicked (typically Event::Toggle(ViewId::SearchBar))
    Search(Event),
}

pub struct TopBar {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
}

impl TopBar {
    pub async fn new(
        rect: Rectangle,
        variant: TopBarVariant,
        title: String,
        context: &mut AppContext,
    ) -> TopBar {
        let id = ID_FEEDER.next();
        let mut children = Vec::new();

        let side = rect.height() as i32;
        let (icon_name, root_event) = match variant {
            TopBarVariant::Back => ("back", Event::Back),
            TopBarVariant::Cancel(event) => ("close", event),
            TopBarVariant::Search(event) => ("search", event),
        };

        let root_icon = Icon::new(icon_name, rect![rect.min, rect.min + side], root_event);
        children.push(Box::new(root_icon) as Box<dyn View>);

        let mut clock_rect = rect![rect.max - pt!(4 * side, side), rect.max - pt!(3 * side, 0)];
        let clock_label = Clock::new(&mut clock_rect, context);
        let title_rect = rect![rect.min.x + side, rect.min.y, clock_rect.min.x, rect.max.y];
        let title_label = Label::new(title_rect, title, Align::Center)
            .event(Some(Event::ToggleNear(ViewId::TitleMenu, title_rect)));
        children.push(Box::new(title_label) as Box<dyn View>);
        children.push(Box::new(clock_label) as Box<dyn View>);

        let capacity = context
            .device
            .battery()
            .capacity()
            .await
            .map_or(0.0, |v| v[0]);
        let status = context
            .device
            .battery()
            .status()
            .await
            .map_or(crate::device::battery::Status::Discharging, |v| v[0]);
        let battery_widget = Battery::new(
            rect![rect.max - pt!(3 * side, side), rect.max - pt!(2 * side, 0)],
            capacity,
            status,
        );
        children.push(Box::new(battery_widget) as Box<dyn View>);

        let name = if context.settings.frontlight {
            "frontlight"
        } else {
            "frontlight-disabled"
        };
        let frontlight_icon = Icon::new(
            name,
            rect![rect.max - pt!(2 * side, side), rect.max - pt!(side, 0)],
            Event::Show(ViewId::Frontlight),
        );
        children.push(Box::new(frontlight_icon) as Box<dyn View>);

        let menu_rect = rect![rect.max - side, rect.max];
        let menu_icon = Icon::new(
            "menu",
            menu_rect,
            Event::ToggleNear(ViewId::MainMenu, menu_rect),
        );
        children.push(Box::new(menu_icon) as Box<dyn View>);

        TopBar { id, rect, children }
    }

    pub fn update_root_icon(&mut self, name: &str, rq: &mut RenderQueue) {
        let icon = self.child_mut(0).downcast_mut::<Icon>().unwrap();
        if icon.name != name {
            icon.name = name.to_string();
            rq.add(RenderData::new(icon.id(), *icon.rect(), UpdateMode::Gui));
        }
    }

    pub fn update_title_label(&mut self, title: &str, rq: &mut RenderQueue) {
        let title_label = self.children[1].as_mut().downcast_mut::<Label>().unwrap();
        title_label.update(title, rq);
    }

    pub fn update_frontlight_icon(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        let name = if context.settings.frontlight {
            "frontlight"
        } else {
            "frontlight-disabled"
        };
        let icon = self.child_mut(4).downcast_mut::<Icon>().unwrap();
        icon.name = name.to_string();
        rq.add(RenderData::new(icon.id(), *icon.rect(), UpdateMode::Gui));
    }

    pub fn update_clock_label(&mut self, rq: &mut RenderQueue) {
        if let Some(clock_label) = self.children[2].downcast_mut::<Clock>() {
            clock_label.update(rq);
        }
    }

    pub async fn update_battery_widget(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        if let Some(battery_widget) = self.children[3].downcast_mut::<Battery>() {
            battery_widget.update(rq, context).await;
        }
    }

    pub async fn reseed(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        self.update_frontlight_icon(rq, context);
        self.update_clock_label(rq);
        self.update_battery_widget(rq, context).await;
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for TopBar {}

#[async_trait::async_trait(?Send)]
impl View for TopBar {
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
            Event::Gesture(GestureEvent::Swipe { start, end, .. })
                if self.rect.includes(start) && self.rect.includes(end) =>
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
        self.children[0].resize(rect![rect.min, rect.min + side], hub, rq, context);
        let clock_width = self.children[2].rect().width() as i32;
        let clock_rect = rect![
            rect.max - pt!(3 * side + clock_width, side),
            rect.max - pt!(3 * side, 0)
        ];
        self.children[1].resize(
            rect![rect.min.x + side, rect.min.y, clock_rect.min.x, rect.max.y],
            hub,
            rq,
            context,
        );
        self.children[2].resize(clock_rect, hub, rq, context);
        self.children[3].resize(
            rect![rect.max - pt!(3 * side, side), rect.max - pt!(2 * side, 0)],
            hub,
            rq,
            context,
        );
        self.children[4].resize(
            rect![rect.max - pt!(2 * side, side), rect.max - pt!(side, 0)],
            hub,
            rq,
            context,
        );
        self.children[5].resize(rect![rect.max - side, rect.max], hub, rq, context);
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
