use crate::device::AppContext;
use crate::geom::Rectangle;
use crate::view::icon::Icon;
use crate::view::label::Label;
use crate::view::{Align, Bus, Event, Hub, ID_FEEDER, Id, RenderQueue, View};

pub struct LabeledIcon {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    event: Event,
}

impl LabeledIcon {
    pub fn new(name: &str, rect: Rectangle, event: Event, text: String) -> LabeledIcon {
        let id = ID_FEEDER.next();
        let mut children = Vec::new();
        let side = rect.height() as i32;

        let icon = Icon::new(
            name,
            rect![rect.min.x, rect.min.y, rect.min.x + side, rect.max.y],
            Event::Validate,
        );
        children.push(Box::new(icon) as Box<dyn View>);

        let label = Label::new(
            rect![rect.min.x + side, rect.min.y, rect.max.x, rect.max.y],
            text,
            Align::Left(0),
        )
        .event(Some(Event::Validate));
        children.push(Box::new(label) as Box<dyn View>);

        LabeledIcon {
            id,
            rect,
            children,
            event,
        }
    }

    pub fn update(&mut self, text: &str, rq: &mut RenderQueue) {
        if let Some(label) = self.children[1].downcast_mut::<Label>() {
            label.update(text, rq);
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for LabeledIcon {}

#[async_trait::async_trait(?Send)]
impl View for LabeledIcon {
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
            Event::Validate => {
                if let Event::Show(view_id) = self.event {
                    bus.push_back(Event::ToggleNear(view_id, self.rect));
                } else {
                    bus.push_back(self.event.clone());
                }
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _context, _rect), fields(rect = ?_rect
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
        self.children[0].resize(
            rect![rect.min.x, rect.min.y, rect.min.x + side, rect.max.y],
            hub,
            rq,
            context,
        );
        self.children[1].resize(
            rect![rect.min.x + side, rect.min.y, rect.max.x, rect.max.y],
            hub,
            rq,
            context,
        );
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
