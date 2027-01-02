#![allow(dead_code)]

use cadmus_macros::Component;

#[derive(Component)]
struct Tree {
    #[child]
    overlay: Vec<Box<dyn std::fmt::Debug>>,
}

fn main() {}
