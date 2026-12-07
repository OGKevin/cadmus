//! Behavioural tests for `#[derive(Component)]`.
//!
//! These live outside the crate because the derive emits `::cadmus_core` paths.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::pin::pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use cadmus_core::device::AppContext;
use cadmus_core::geom::Rectangle;
use cadmus_core::view::Event;
use cadmus_core::view::component::{
    AnyComponent, Children, Component, Ctx, DynComponent, Element, LaidOut, Pass, Placement, boxed,
    dispatch,
};

type Log = Arc<Mutex<Vec<u8>>>;

struct Probe {
    id: u8,
    consume: bool,
    emit: Option<u8>,
    log: Log,
    rect: LaidOut,
}

impl Probe {
    fn new(id: u8, log: &Log) -> Self {
        Self {
            id,
            consume: false,
            emit: None,
            log: Arc::clone(log),
            rect: LaidOut::default(),
        }
    }
}

impl Component for Probe {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(self.id);
        if let Some(message) = self.emit {
            ctx.emit(message);
        }
        self.consume
    }

    fn render(&self, _context: &mut AppContext) {}
}

impl Children<u8> for Probe {
    fn rect(&self) -> &Rectangle {
        self.rect.get()
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        self.rect.set(rect, placement);
    }

    fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        self.log.lock().expect("log lock").push(self.id);
    }

    fn for_each_child_ref(&self, _f: &mut dyn FnMut(&dyn AnyComponent)) {}

    async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        false
    }
}

#[derive(cadmus_core::view::component::Component)]
struct Tree {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child]
    first: Probe,
    #[child]
    maybe: Option<Probe>,
    #[child]
    many: Vec<Probe>,
    #[child]
    erased: Vec<Box<dyn DynComponent>>,
}

impl Component for Tree {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(0);
        false
    }

    fn render(&self, _context: &mut AppContext) {}
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("component future suspended; handlers must not await I/O"),
    }
}

fn tree(log: &Log) -> Tree {
    Tree {
        log: Arc::clone(log),
        rect: LaidOut::default(),
        first: Probe::new(1, log),
        maybe: Some(Probe::new(2, log)),
        many: vec![Probe::new(3, log), Probe::new(4, log)],
        erased: vec![boxed(Probe::new(5, log), |_: u8| Some(Event::Focus(None)))],
    }
}

fn visit(tree: &mut Tree) {
    Children::<u8>::for_each_child(tree, &mut |child: &mut dyn AnyComponent| {
        child.for_each_child(&mut |_: &mut dyn AnyComponent| {});
    });
}

#[test]
fn for_each_child_visits_in_declaration_order() {
    let log = Log::default();
    let mut tree = tree(&log);

    visit(&mut tree);

    assert_eq!(*log.lock().expect("log lock"), vec![1, 2, 3, 4, 5]);
}

#[test]
fn absent_option_and_empty_vecs_are_skipped() {
    let log = Log::default();
    let mut tree = tree(&log);
    tree.maybe = None;
    tree.many.clear();
    tree.erased.clear();

    visit(&mut tree);

    assert_eq!(*log.lock().expect("log lock"), vec![1]);
}

#[test]
fn dispatch_runs_children_in_reverse_then_self() {
    let log = Log::default();
    let mut tree = tree(&log);
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut tree, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(*log.lock().expect("log lock"), vec![5, 4, 3, 2, 1, 0]);
}

#[test]
fn consuming_child_stops_dispatch() {
    let log = Log::default();
    let mut tree = tree(&log);
    tree.many[1].consume = true;
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut tree, &Event::Focus(None), &mut ctx));

    assert!(handled);
    assert_eq!(*log.lock().expect("log lock"), vec![5, 4]);
}

#[derive(cadmus_core::view::component::Component)]
struct Elements {
    log: Log,
    messages: Log,
    #[rect]
    rect: LaidOut,
    #[child]
    first: Element<u8>,
    #[child]
    maybe: Option<Element<u8>>,
    #[child]
    many: Vec<Element<u8>>,
}

impl Component for Elements {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(0);
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, msg: u8, _ctx: &mut Ctx<u8>) {
        self.messages.lock().expect("messages lock").push(msg);
    }
}

fn probe(id: u8, log: &Log) -> Probe {
    let mut probe = Probe::new(id, log);
    probe.emit = Some(id);
    probe
}

#[test]
fn element_children_dispatch_in_reverse_and_map_messages() {
    let log = Log::default();
    let messages = Log::default();
    let mut elements = Elements {
        log: Arc::clone(&log),
        messages: Arc::clone(&messages),
        rect: LaidOut::default(),
        first: Element::new(probe(1, &log)),
        maybe: Some(Element::map(probe(2, &log), |message| message + 10)),
        many: vec![
            Element::map(probe(3, &log), |message| message + 20),
            Element::new(probe(4, &log)),
        ],
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut elements, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(*log.lock().expect("log lock"), vec![4, 3, 2, 1, 0]);
    assert_eq!(*messages.lock().expect("messages lock"), vec![4, 23, 12, 1]);
}

#[test]
fn boxed_child_dispatches_through_dyn_and_maps_messages_to_events() {
    let log = Log::default();
    let mut probe = Probe::new(9, &log);
    probe.emit = Some(9);
    probe.consume = true;
    let mut child: Box<dyn DynComponent> = boxed(probe, |message: u8| {
        (message == 9).then_some(Event::Focus(None))
    });
    let mut pass = Pass::default();
    let mut bus = VecDeque::new();

    let handled = block_on(child.handle_event_dyn(&Event::Focus(None), &mut pass, &mut bus));

    assert!(handled);
    assert_eq!(*log.lock().expect("log lock"), vec![9]);
    assert!(matches!(bus.front(), Some(Event::Focus(None))));
    assert_eq!(bus.len(), 1);
}

#[derive(cadmus_core::view::component::Component)]
struct Relay {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child]
    probe: Probe,
}

impl Component for Relay {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, message: u8, _ctx: &mut Ctx<u8>) {
        self.log.lock().expect("log lock").push(100 + message);
    }
}

#[test]
fn child_message_reaches_parent_update_and_not_the_bus() {
    let log = Log::default();
    let mut relay = Relay {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        probe: Probe {
            emit: Some(7),
            ..Probe::new(1, &log)
        },
    };
    let mut ctx = Ctx::new();

    block_on(dispatch(&mut relay, &Event::Focus(None), &mut ctx));

    assert_eq!(*log.lock().expect("log lock"), vec![1, 107]);
    let (_, bus) = ctx.pass_and_events_mut();
    assert!(bus.is_empty());
}

#[derive(Debug, PartialEq)]
enum PanelMsg {
    Slider(u8),
}

#[derive(cadmus_core::view::component::Component)]
struct Panel {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(map = PanelMsg::Slider)]
    slider: Probe,
}

impl Component for Panel {
    type Message = PanelMsg;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<PanelMsg>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, message: PanelMsg, _ctx: &mut Ctx<PanelMsg>) {
        let PanelMsg::Slider(value) = message;
        self.log.lock().expect("log lock").push(200 + value);
    }
}

#[test]
fn mapped_child_message_is_converted_before_parent_update() {
    let log = Log::default();
    let mut panel = Panel {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        slider: Probe {
            emit: Some(7),
            ..Probe::new(1, &log)
        },
    };
    let mut ctx = Ctx::new();

    block_on(dispatch(&mut panel, &Event::Focus(None), &mut ctx));

    assert_eq!(*log.lock().expect("log lock"), vec![1, 207]);
}

struct Tap<M> {
    message: M,
    rect: LaidOut,
}

impl<M: Clone> Component for Tap<M> {
    type Message = M;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<M>) -> bool {
        ctx.emit(self.message.clone());
        true
    }

    fn render(&self, _context: &mut AppContext) {}
}

impl<M: Clone> Children<M> for Tap<M> {
    fn rect(&self) -> &Rectangle {
        self.rect.get()
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        self.rect.set(rect, placement);
    }

    fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {}

    fn for_each_child_ref(&self, _f: &mut dyn FnMut(&dyn AnyComponent)) {}

    async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<M>) -> bool {
        false
    }
}

#[derive(cadmus_core::view::component::Component)]
struct Shelf {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child]
    tap: Tap<u8>,
}

impl Component for Shelf {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, message: u8, _ctx: &mut Ctx<u8>) {
        self.log.lock().expect("log lock").push(message);
    }
}

#[test]
fn leaf_generic_over_parent_message_delivers_to_parent_update() {
    let log = Log::default();
    let mut shelf = Shelf {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        tap: Tap {
            message: 5,
            rect: LaidOut::default(),
        },
    };
    let mut ctx = Ctx::new();

    block_on(dispatch(&mut shelf, &Event::Focus(None), &mut ctx));

    assert_eq!(*log.lock().expect("log lock"), vec![5]);
}

#[derive(cadmus_core::view::component::Component)]
struct Holder {
    #[rect]
    rect: LaidOut,
    shared: Rc<RefCell<Vec<u8>>>,
}

impl Component for Holder {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
        let shared = Rc::clone(&self.shared);
        std::future::ready(()).await;
        shared.borrow_mut().push(1);
        ctx.emit(1);
        true
    }

    fn render(&self, _context: &mut AppContext) {}
}

#[test]
fn component_future_may_hold_non_send_state_across_await() {
    let shared = Rc::new(RefCell::new(Vec::new()));
    let mut holder = Holder {
        rect: LaidOut::default(),
        shared: Rc::clone(&shared),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut holder, &Event::Focus(None), &mut ctx));

    assert!(handled);
    assert_eq!(*shared.borrow(), vec![1]);
}

#[derive(Debug, PartialEq)]
enum StepMsg {
    Button(u8),
}

#[derive(cadmus_core::view::component::Component)]
struct Stepper {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(map = StepMsg::Button)]
    up: Probe,
    #[child(map = StepMsg::Button)]
    down: Probe,
}

impl Component for Stepper {
    type Message = StepMsg;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<StepMsg>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, message: StepMsg, ctx: &mut Ctx<StepMsg>) {
        let StepMsg::Button(value) = message;
        self.log.lock().expect("log lock").push(30 + value);
        ctx.emit(StepMsg::Button(value));
    }
}

#[derive(Debug, PartialEq)]
enum DialogMsg {
    Stepper(StepMsg),
}

#[derive(cadmus_core::view::component::Component)]
struct Dialog {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(map = DialogMsg::Stepper)]
    stepper: Stepper,
}

impl Component for Dialog {
    type Message = DialogMsg;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<DialogMsg>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}

    fn update(&mut self, message: DialogMsg, _ctx: &mut Ctx<DialogMsg>) {
        let DialogMsg::Stepper(StepMsg::Button(value)) = message;
        self.log.lock().expect("log lock").push(40 + value);
    }
}

#[test]
fn two_level_mapped_child_message_reaches_grandparent_update() {
    let log = Log::default();
    let mut dialog = Dialog {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        stepper: Stepper {
            log: Arc::clone(&log),
            rect: LaidOut::default(),
            up: Probe {
                emit: Some(7),
                ..Probe::new(1, &log)
            },
            down: Probe::new(2, &log),
        },
    };
    let mut ctx = Ctx::new();

    block_on(dispatch(&mut dialog, &Event::Focus(None), &mut ctx));

    assert_eq!(*log.lock().expect("log lock"), vec![2, 1, 37, 47]);
}
