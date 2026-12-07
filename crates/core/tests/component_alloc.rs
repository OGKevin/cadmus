//! Verifies that typed `#[child]` dispatch performs no heap allocation per event.
//!
//! The counting allocator is process-wide, so this file holds only allocation
//! tests and counts per thread to ignore the test harness's own threads.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use cadmus_core::device::AppContext;
use cadmus_core::geom::Rectangle;
use cadmus_core::view::Event;
use cadmus_core::view::component::{
    AnyComponent, Children, Component, Ctx, LaidOut, Placement, dispatch,
};

struct CountingAlloc;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn allocations_during(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    f();
    ALLOCATIONS.with(Cell::get) - before
}

type Log = Arc<Mutex<Vec<u8>>>;

struct Leaf {
    id: u8,
    log: Log,
    rect: LaidOut,
}

impl Component for Leaf {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        self.log.lock().expect("log lock").push(self.id);
        false
    }

    fn render(&self, _context: &mut AppContext) {}
}

impl Children<u8> for Leaf {
    fn rect(&self) -> &Rectangle {
        self.rect.get()
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        self.rect.set(rect, placement);
    }

    fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {}

    fn for_each_child_ref(&self, _f: &mut dyn FnMut(&dyn AnyComponent)) {}

    async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
        false
    }
}

#[derive(cadmus_core::view::component::Component)]
struct Panel {
    log: Log,
    #[rect]
    rect: LaidOut,
    #[child]
    first: Leaf,
    #[child]
    maybe: Option<Leaf>,
    #[child]
    many: Vec<Leaf>,
}

impl Component for Panel {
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

#[test]
fn counting_allocator_observes_box_allocation() {
    let allocated = allocations_during(|| {
        let boxed = Box::new(7_u64);
        std::hint::black_box(&boxed);
    });

    assert!(allocated >= 1);
}

#[test]
fn typed_child_dispatch_allocates_nothing_per_event() {
    let log: Log = Arc::new(Mutex::new(Vec::with_capacity(4096)));
    let leaf = |id| Leaf {
        id,
        log: Arc::clone(&log),
        rect: LaidOut::default(),
    };
    let mut panel = Panel {
        log: Arc::clone(&log),
        rect: LaidOut::default(),
        first: leaf(1),
        maybe: Some(leaf(2)),
        many: vec![leaf(3), leaf(4)],
    };
    let mut ctx = Ctx::new();
    let evt = Event::Focus(None);

    block_on(dispatch(&mut panel, &evt, &mut ctx));

    let allocated = allocations_during(|| {
        for _ in 0..100 {
            block_on(dispatch(&mut panel, &evt, &mut ctx));
        }
    });

    assert_eq!(allocated, 0);
    assert_eq!(log.lock().expect("log lock").len(), 5 * 101);
}
