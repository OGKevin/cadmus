//! Type-erased children of reusable containers.
//!
//! A container such as a stack or frame holds its children as [`Element`]s, so
//! one `Vec<Element<M>>` can hold components of different types that all emit
//! `M`. Each element costs one heap box. Dispatch skips the box when a
//! positional event misses the element's rectangle.

use std::pin::Pin;

use taffy::{AvailableSpace, Size, Style};

use crate::device::AppContext;
use crate::geom::Rectangle;
use crate::view::Event;

use super::{
    AnyComponent, Boxed, Children, Component, Ctx, Placement, Refresh, dispatch, is_drag, position,
    reaches,
};

/// A child of a reusable container, typed by the message `M` its parent handles
/// instead of by its component type.
///
/// Use [`Element::new`] when the component's message is already `M`, and
/// [`Element::map`] to convert it first. The container dispatches to the element
/// and routes the messages it gets back through its own `update`:
///
/// ```ignore
/// #[derive(Component)]
/// struct Column {
///     #[rect]
///     rect: LaidOut,
///     #[child]
///     label: Element<Msg>,
///     #[child]
///     slider: Element<Msg>,
/// }
///
/// let column = Column {
///     rect: LaidOut::default(),
///     label: Element::new(label),
///     slider: Element::map(slider, Msg::Slider),
/// };
/// ```
pub struct Element<M>(Box<dyn ErasedElement<M>>);

trait ErasedElement<M>: AnyComponent {
    fn dispatch_erased<'a>(
        &'a mut self,
        evt: &'a Event,
        ctx: &'a mut Ctx<M>,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>>;
}

impl<C, F, M> ErasedElement<M> for Boxed<C, F>
where
    C: Component + Children<<C as Component>::Message> + 'static,
    F: Fn(<C as Component>::Message) -> M + 'static,
{
    fn dispatch_erased<'a>(
        &'a mut self,
        evt: &'a Event,
        ctx: &'a mut Ctx<M>,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(async move {
            let owner = *<C as Children<<C as Component>::Message>>::rect(&self.component);
            let mut child = ctx.child(owner);
            let handled = dispatch(&mut self.component, evt, &mut child).await;
            for message in ctx.absorb(child) {
                ctx.emit((self.mapper)(message));
            }
            handled
        })
    }
}

impl<M: 'static> Element<M> {
    pub fn new<C>(component: C) -> Self
    where
        C: Component<Message = M> + Children<M> + 'static,
    {
        Self::map(component, std::convert::identity::<M>)
    }

    pub fn map<C, F>(component: C, mapper: F) -> Self
    where
        C: Component + Children<<C as Component>::Message> + 'static,
        F: Fn(<C as Component>::Message) -> M + 'static,
    {
        Self(Box::new(Boxed { component, mapper }))
    }

    /// Dispatches an event to the element's subtree. An event that misses the
    /// element's rectangle, or that another component already claimed, returns
    /// before the dispatch future is boxed.
    pub async fn dispatch(&mut self, evt: &Event, ctx: &mut Ctx<M>) -> bool {
        let captured_drag = ctx.pass.captured && is_drag(evt);
        if !reaches(
            self.0.rect(),
            position(evt),
            captured_drag,
            ctx.pass.claimed,
        ) {
            return false;
        }
        self.0.dispatch_erased(evt, ctx).await
    }
}

impl<M: 'static> AnyComponent for Element<M> {
    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        self.0.for_each_child(f);
    }

    fn rect(&self) -> &Rectangle {
        self.0.rect()
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        self.0.place(rect, placement);
    }

    fn style(&self) -> Style {
        self.0.style()
    }

    fn measure(
        &self,
        context: &mut AppContext,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        self.0.measure(context, known, available)
    }

    fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent)) {
        self.0.for_each_child_ref(f);
    }

    fn render(&self, context: &mut AppContext) {
        self.0.render(context);
    }

    fn captures_pointer(&self) -> bool {
        self.0.captures_pointer()
    }

    fn refresh(&self) -> Refresh {
        self.0.refresh()
    }

    fn laid_out(&mut self, context: &mut AppContext) -> bool {
        self.0.laid_out(context)
    }

    fn opaque(&self) -> bool {
        self.0.opaque()
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use crate::view::component::LaidOut;

    struct Button {
        rect: LaidOut,
        clicks: u16,
    }

    impl Component for Button {
        type Message = u16;

        async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<u16>) -> bool {
            if let Event::Gesture(GestureEvent::Tap(_)) = evt {
                self.clicks += 1;
                ctx.emit(self.clicks);
                true
            } else {
                false
            }
        }
    }

    impl Children<u16> for Button {
        fn rect(&self) -> &Rectangle {
            self.rect.get()
        }

        fn place(&mut self, rect: Rectangle, placement: Placement) {
            self.rect.set(rect, placement);
        }

        fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {}

        fn for_each_child_ref(&self, _f: &mut dyn FnMut(&dyn AnyComponent)) {}

        async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<u16>) -> bool {
            false
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("element future suspended"),
        }
    }

    fn button_at(min: Point, max: Point) -> Button {
        Button {
            rect: LaidOut::at(Rectangle::new(min, max)),
            clicks: 0,
        }
    }

    fn tap(x: i32, y: i32) -> Event {
        Event::Gesture(GestureEvent::Tap(Point::new(x, y)))
    }

    #[test]
    fn mapped_child_message_reaches_parent_as_mapped_value() {
        let mut element: Element<String> = Element::map(
            button_at(Point::new(0, 0), Point::new(100, 100)),
            |clicks| format!("clicked {clicks}"),
        );
        let mut ctx = Ctx::new();

        let handled = block_on(element.dispatch(&tap(10, 10), &mut ctx));

        assert!(handled);
        assert_eq!(ctx.messages, vec!["clicked 1".to_string()]);
    }

    #[test]
    fn unmapped_child_message_passes_through_new() {
        let mut element: Element<u16> =
            Element::new(button_at(Point::new(0, 0), Point::new(100, 100)));
        let mut ctx = Ctx::new();

        block_on(element.dispatch(&tap(10, 10), &mut ctx));

        assert_eq!(ctx.messages, vec![1]);
    }

    #[test]
    fn positional_event_outside_rect_is_not_handled() {
        let mut element: Element<u16> =
            Element::new(button_at(Point::new(0, 0), Point::new(100, 100)));
        let mut ctx = Ctx::new();

        let handled = block_on(element.dispatch(&tap(500, 500), &mut ctx));

        assert!(!handled);
        assert!(ctx.messages.is_empty());
    }

    #[derive(crate::view::component::Component)]
    #[component(message = M)]
    struct Column<M> {
        #[rect]
        rect: LaidOut,
        #[child]
        items: Vec<Element<M>>,
    }

    #[test]
    fn generic_container_dispatches_through_element_children() {
        let mut column = Column {
            rect: LaidOut::at(Rectangle::new(Point::new(0, 0), Point::new(200, 200))),
            items: vec![
                Element::new(button_at(Point::new(0, 0), Point::new(100, 100))),
                Element::map(
                    button_at(Point::new(100, 100), Point::new(200, 200)),
                    |clicks| clicks * 10,
                ),
            ],
        };
        let mut ctx = Ctx::new();

        let handled = block_on(crate::view::component::dispatch(
            &mut column,
            &tap(150, 150),
            &mut ctx,
        ));

        assert!(handled);
        assert_eq!(ctx.messages, vec![10]);
    }
}
