#![allow(dead_code)]

use cadmus_macros::Component;

struct LaidOut;

#[derive(Component)]
#[component(fast)]
struct Tree {
    #[rect]
    rect: LaidOut,
}

fn main() {}
