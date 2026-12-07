#![allow(dead_code)]

use cadmus_core::device::AppContext;
use cadmus_core::geom::Rectangle;
use cadmus_core::view::Event;
use cadmus_core::view::component::{AnyComponent, Children, Component, Ctx, LaidOut, Placement};

struct Leaf {
    rect: LaidOut,
}

impl Component for Leaf {
    type Message = u8;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<u8>) -> bool {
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

enum Msg {
    Slider(String),
}

#[derive(cadmus_core::view::component::Component)]
struct Panel {
    #[rect]
    rect: LaidOut,
    #[child(map = Msg::Slider)]
    slider: Leaf,
}

impl Component for Panel {
    type Message = Msg;

    async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<Msg>) -> bool {
        false
    }

    fn render(&self, _context: &mut AppContext) {}
}

fn main() {}
