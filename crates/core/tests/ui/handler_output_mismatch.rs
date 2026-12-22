use std::convert::Infallible;

use cadmus_core::view::component::{Component, Ctx, LaidOut};

#[derive(cadmus_core::view::component::Component)]
struct Leaf {
    #[rect]
    rect: LaidOut,
}

impl Component for Leaf {
    type Output = u8;
}

#[derive(cadmus_core::view::component::Component)]
#[component(output = Infallible)]
struct Panel {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_leaf)]
    leaf: Leaf,
}

impl Panel {
    async fn on_leaf(&mut self, _output: String, _ctx: &mut Ctx<Infallible>) {}
}

fn main() {
    let _ = Panel {
        rect: LaidOut::default(),
        leaf: Leaf {
            rect: LaidOut::default(),
        },
    };
}
