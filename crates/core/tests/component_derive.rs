//! Behavioural tests for `#[derive(Component)]`.
//!
//! These live outside the crate because the derive emits `::cadmus_core` paths.

use std::cell::RefCell;
use std::convert::Infallible;
use std::pin::pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use cadmus_core::geom::Rectangle;
use cadmus_core::view::Event;
use cadmus_core::view::component::{
    AnyComponent, Children, Component, Ctx, LaidOut, Placement, dispatch,
};

type Log = Arc<Mutex<Vec<u8>>>;

struct Probe {
    id: u8,
    consume: bool,
    output: Option<u8>,
    log: Log,
    rect: LaidOut,
}

impl Probe {
    fn new(id: u8, log: &Log) -> Self {
        Self {
            id,
            consume: false,
            output: None,
            log: Arc::clone(log),
            rect: LaidOut::default(),
        }
    }
}

fn reporting(id: u8, output: u8, log: &Log) -> Probe {
    let mut probe = Probe::new(id, log);
    probe.output = Some(output);
    probe
}

impl Component for Probe {
    type Output = u8;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(self.id);
        if let Some(output) = self.output {
            ctx.emit(output);
        }
        self.consume
    }
}

impl Children for Probe {
    fn rect(&self) -> &Rectangle {
        self.rect.get()
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        self.rect.set(rect, placement);
    }

    fn is_hidden(&self) -> bool {
        self.rect.is_hidden()
    }

    fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        self.log.lock().expect("log lock").push(self.id);
    }

    fn for_each_child_ref<'a>(&'a self, _f: &mut dyn FnMut(&'a dyn AnyComponent)) {}

    async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        false
    }
}

#[derive(cadmus_core::view::component::Component)]
struct Tree {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_first)]
    first: Probe,
    #[child(on = Self::on_maybe)]
    maybe: Option<Probe>,
    #[child(on = Self::on_many)]
    many: Vec<Probe>,
}

impl Tree {
    async fn on_first(&mut self, _output: u8, _ctx: &mut Ctx<u8>) {}

    async fn on_maybe(&mut self, _output: u8, _ctx: &mut Ctx<u8>) {}

    async fn on_many(&mut self, _index: usize, _output: u8, _ctx: &mut Ctx<u8>) {}
}

impl Component for Tree {
    type Output = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(0);
        false
    }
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
    }
}

fn visit(tree: &mut Tree) {
    Children::for_each_child(tree, &mut |child: &mut dyn AnyComponent| {
        child.for_each_child(&mut |_: &mut dyn AnyComponent| {});
    });
}

#[test]
fn for_each_child_visits_in_declaration_order() {
    let log = Log::default();
    let mut tree = tree(&log);

    visit(&mut tree);

    assert_eq!(*log.lock().expect("log lock"), vec![1, 2, 3, 4]);
}

#[test]
fn absent_option_and_empty_vecs_are_skipped() {
    let log = Log::default();
    let mut tree = tree(&log);
    tree.maybe = None;
    tree.many.clear();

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
    assert_eq!(*log.lock().expect("log lock"), vec![4, 3, 2, 1, 0]);
}

#[test]
fn consuming_child_stops_dispatch() {
    let log = Log::default();
    let mut tree = tree(&log);
    tree.many[1].consume = true;
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut tree, &Event::Focus(None), &mut ctx));

    assert!(handled);
    assert_eq!(*log.lock().expect("log lock"), vec![4]);
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = u8)]
struct Relay {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_probe)]
    probe: Probe,
    received: Vec<u8>,
}

impl Relay {
    async fn on_probe(&mut self, output: u8, _ctx: &mut Ctx<u8>) {
        self.received.push(output);
    }
}

#[test]
fn handler_receives_the_output_and_mutates_its_owner() {
    let log = Log::default();
    let mut relay = Relay {
        rect: LaidOut::default(),
        probe: Probe {
            output: Some(7),
            ..Probe::new(1, &log)
        },
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut relay, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(*log.lock().expect("log lock"), vec![1]);
    assert_eq!(relay.received, vec![7]);
}

#[test]
fn handler_runs_when_the_child_consumes_the_event_too() {
    let log = Log::default();
    let mut relay = Relay {
        rect: LaidOut::default(),
        probe: Probe {
            consume: true,
            output: Some(7),
            ..Probe::new(1, &log)
        },
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut relay, &Event::Focus(None), &mut ctx));

    assert!(handled);
    assert_eq!(*log.lock().expect("log lock"), vec![1]);
    assert_eq!(relay.received, vec![7]);
}

#[derive(cadmus_core::view::component::Component)]
struct Tap<O: Clone> {
    output: O,
    #[rect]
    rect: LaidOut,
}

impl<O: Clone> Component for Tap<O> {
    type Output = O;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<O>) -> bool {
        ctx.emit(self.output.clone());
        true
    }
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = u8)]
struct Shelf {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_tap)]
    tap: Tap<u8>,
}

impl Shelf {
    async fn on_tap(&mut self, output: u8, _ctx: &mut Ctx<u8>) {
        self.log.lock().expect("log lock").push(output);
    }
}

#[test]
fn leaf_generic_over_output_delivers_to_its_handler() {
    let log = Log::default();
    let mut shelf = Shelf {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        tap: Tap {
            output: 5,
            rect: LaidOut::default(),
        },
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut shelf, &Event::Focus(None), &mut ctx));

    assert!(handled);
    assert_eq!(*log.lock().expect("log lock"), vec![5]);
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct List {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_row)]
    rows: Vec<Probe>,
    received: Vec<(usize, u8)>,
}

impl List {
    async fn on_row(&mut self, index: usize, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.received.push((index, output));
    }
}

#[test]
fn vec_handlers_get_the_right_index() {
    let log = Log::default();
    let mut list = List {
        rect: LaidOut::default(),
        rows: vec![
            reporting(1, 10, &log),
            reporting(2, 20, &log),
            reporting(3, 30, &log),
        ],
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut list, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(list.received, vec![(2, 30), (1, 20), (0, 10)]);
    assert_eq!(*log.lock().expect("log lock"), vec![3, 2, 1]);
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Maybe {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_child)]
    child: Option<Probe>,
    received: Vec<u8>,
}

impl Maybe {
    async fn on_child(&mut self, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.received.push(output);
    }
}

#[test]
fn option_child_handler_runs_only_while_present() {
    let log = Log::default();
    let mut maybe = Maybe {
        rect: LaidOut::default(),
        child: Some(reporting(1, 9, &log)),
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut maybe, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(maybe.received, vec![9]);
    assert_eq!(*log.lock().expect("log lock"), vec![1]);

    maybe.child = None;
    maybe.received.clear();
    log.lock().expect("log lock").clear();
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut maybe, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert!(maybe.received.is_empty());
    assert!(log.lock().expect("log lock").is_empty());
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Shrinker {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_item)]
    items: Vec<Probe>,
    received: Vec<(usize, u8)>,
}

impl Shrinker {
    async fn on_item(&mut self, index: usize, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.received.push((index, output));
        self.items.truncate(1);
    }
}

#[test]
fn handler_shrinking_vec_during_broadcast_does_not_panic() {
    let log = Log::default();
    let mut shrinker = Shrinker {
        rect: LaidOut::default(),
        items: vec![
            reporting(1, 1, &log),
            reporting(2, 2, &log),
            reporting(3, 3, &log),
        ],
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut shrinker, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(shrinker.received, vec![(2, 3), (0, 1)]);
    assert_eq!(*log.lock().expect("log lock"), vec![3, 1]);
}

#[derive(cadmus_core::view::component::Component)]
struct Multi {
    #[rect]
    rect: LaidOut,
    outputs: Vec<u8>,
}

impl Component for Multi {
    type Output = u8;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
        for &output in &self.outputs {
            ctx.emit(output);
        }
        false
    }
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = u8)]
struct Middle {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_multi)]
    multi: Multi,
}

impl Middle {
    async fn on_multi(&mut self, output: u8, ctx: &mut Ctx<u8>) {
        ctx.emit(output);
    }
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Top {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_middle)]
    middle: Middle,
    received: Vec<u8>,
}

impl Top {
    async fn on_middle(&mut self, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.received.push(output);
    }
}

#[test]
fn several_outputs_from_one_broadcast_reach_the_owners_owner_in_order() {
    let mut top = Top {
        rect: LaidOut::default(),
        middle: Middle {
            rect: LaidOut::default(),
            multi: Multi {
                rect: LaidOut::default(),
                outputs: vec![1, 2, 3],
            },
        },
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut top, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(top.received, vec![1, 2, 3]);
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = u8)]
struct Stepper {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_button)]
    up: Probe,
    #[child(on = Self::on_button)]
    down: Probe,
}

impl Stepper {
    async fn on_button(&mut self, output: u8, ctx: &mut Ctx<u8>) {
        self.log.lock().expect("log lock").push(30 + output);
        ctx.emit(output);
    }
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = u8)]
struct Doubler {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_probe)]
    probe: Probe,
}

impl Doubler {
    async fn on_probe(&mut self, output: u8, ctx: &mut Ctx<u8>) {
        ctx.emit(output);
        ctx.emit(output + 1);
    }
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Collector {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_doubler)]
    doubler: Doubler,
    received: Vec<u8>,
}

impl Collector {
    async fn on_doubler(&mut self, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.received.push(output);
    }
}

#[test]
fn handler_emitting_twice_delivers_both_outputs_in_order() {
    let log = Log::default();
    let mut collector = Collector {
        rect: LaidOut::default(),
        doubler: Doubler {
            rect: LaidOut::default(),
            probe: reporting(1, 5, &log),
        },
        received: Vec::new(),
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut collector, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(collector.received, vec![5, 6]);
}
#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Dialog {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_stepper)]
    stepper: Stepper,
}

impl Dialog {
    async fn on_stepper(&mut self, output: u8, _ctx: &mut Ctx<Infallible>) {
        self.log.lock().expect("log lock").push(40 + output);
    }
}

#[test]
fn two_levels_of_owners_deliver_each_output() {
    let log = Log::default();
    let mut dialog = Dialog {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        stepper: Stepper {
            log: Arc::clone(&log),
            rect: LaidOut::default(),
            up: reporting(1, 7, &log),
            down: Probe::new(2, &log),
        },
    };
    let mut ctx = Ctx::new();

    let handled = block_on(dispatch(&mut dialog, &Event::Focus(None), &mut ctx));

    assert!(!handled);
    assert_eq!(*log.lock().expect("log lock"), vec![2, 1, 37, 47]);
}

#[derive(cadmus_core::view::component::Component)]
struct Holder {
    #[rect]
    rect: LaidOut,
    shared: Rc<RefCell<Vec<u8>>>,
}

impl Component for Holder {
    type Output = u8;

    async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
        let shared = Rc::clone(&self.shared);
        std::future::ready(()).await;
        shared.borrow_mut().push(1);
        ctx.emit(1);
        true
    }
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
