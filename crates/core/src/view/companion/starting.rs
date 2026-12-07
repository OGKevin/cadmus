//! Companion starting view: a full-screen loading message with the Stop Companion
//! button, shown while the public listener comes up. The button closes the view
//! via `Event::Close(ViewId::Companion)`, which also stops the listener; other
//! taps do nothing.

use super::stop_metrics;
use crate::device::AppContext;
use crate::fl;
use crate::geom::Rectangle;
#[expect(deprecated)]
use crate::view::button::Button;
use crate::view::loading::LoadingView;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderQueue, View, ViewId};

pub(crate) struct CompanionStartingView {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
}

#[expect(deprecated)]
impl CompanionStartingView {
    pub(crate) fn new(context: &mut AppContext) -> CompanionStartingView {
        let (width, height) = context.display.dims;
        let rect = rect![0, 0, width as i32, height as i32];
        let mut view = CompanionStartingView {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::with_capacity(2),
        };
        view.children.push(Box::new(LoadingView::new(
            rect,
            fl!("companion-view-starting").to_string(),
            None,
        )) as Box<dyn View>);
        view.children.push(Box::new(Button::new(
            Rectangle::default(),
            Event::Close(ViewId::Companion),
            fl!("companion-view-stop").to_string(),
        )) as Box<dyn View>);
        view.layout(context);
        view
    }

    fn layout(&mut self, context: &mut AppContext) {
        let (width, height) = context.display.dims;
        let stop = stop_metrics(context);
        *self.children[0].rect_mut() = self.rect;
        let button_left = (width as i32 - stop.width) / 2;
        let button_bottom = height as i32 - stop.padding;
        *self.children[1].rect_mut() = rect![
            button_left,
            button_bottom - stop.height,
            button_left + stop.width,
            button_bottom
        ];
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for CompanionStartingView {}

#[async_trait::async_trait(?Send)]
impl View for CompanionStartingView {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _hub, _bus, _rq, _context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        _bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        matches!(*evt, Event::Gesture(..))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _context, _rect), fields(rect = ?_rect)))]
    fn render(&self, _context: &mut AppContext, _rect: Rectangle) {}

    fn resize(
        &mut self,
        rect: Rectangle,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.rect = rect;
        self.layout(context);
        for child in &mut self.children {
            let child_rect = *child.rect();
            child.resize(child_rect, hub, rq, context);
        }
    }

    fn is_background(&self) -> bool {
        true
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

    fn view_id(&self) -> Option<ViewId> {
        Some(ViewId::Companion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use std::collections::VecDeque;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn starting_view_is_a_companion_background_view() {
        let mut context = create_test_context().await;
        let view = CompanionStartingView::new(&mut context);
        assert_eq!(view.view_id(), Some(ViewId::Companion));
        assert!(view.is_background());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_button_tap_asks_to_close_once() {
        let mut context = create_test_context().await;
        let (hub, mut receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = CompanionStartingView::new(&mut context);

        let button = view.children[1].rect().center();
        let event = Event::Gesture(GestureEvent::Tap(button));
        assert!(
            crate::view::handle_event(&mut view, &event, &hub, &mut bus, &mut rq, &mut context)
                .await
        );
        assert!(receiver.try_recv().is_err(), "nothing reaches the hub");
        assert!(matches!(
            bus.pop_front(),
            Some(Event::Close(ViewId::Companion))
        ));
        assert!(bus.is_empty(), "the Stop tap closes exactly once");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn taps_outside_the_stop_button_are_swallowed() {
        let mut context = create_test_context().await;
        let (hub, mut receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = CompanionStartingView::new(&mut context);

        for point in [view.children[0].rect().center(), Point::new(10, 10)] {
            let event = Event::Gesture(GestureEvent::Tap(point));
            assert!(
                crate::view::handle_event(&mut view, &event, &hub, &mut bus, &mut rq, &mut context)
                    .await
            );
        }
        assert!(bus.is_empty(), "no event reaches the parent bus");
        assert!(receiver.try_recv().is_err(), "nothing reaches the hub");
    }
}
