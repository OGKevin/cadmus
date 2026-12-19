//! Empty space in a flex container.
//!
//! A spacer draws nothing and handles nothing. It only takes room in its
//! parent: [`Spacer::grow`] takes a share of the free space of the main axis,
//! and [`Spacer::fixed`] takes a fixed size that never shrinks.
//!
//! ```ignore
//! let window = Stack::column()
//!     .child(Spacer::grow(1.0))
//!     .child(panel)
//!     .child(Spacer::grow(2.0));
//! ```
//!
//! The two spacers share the free height 1:2, which puts the panel one third
//! down its parent.

use std::marker::PhantomData;

use taffy::{Dimension, Size, Style};

use super::LaidOut;

/// Empty space that is generic over the message type of its parent, so that the
/// parent can hold it as an unmapped child.
#[derive(crate::view::component::Component)]
#[component(message = M)]
pub struct Spacer<M> {
    #[rect]
    rect: LaidOut,
    #[style]
    style: Style,
    message: PhantomData<fn() -> M>,
}

impl<M> Spacer<M> {
    /// Space that takes `grow` shares of the free space of its parent's main
    /// axis. Two spacers with `1.0` and `2.0` split the free space 1:2.
    pub fn grow(grow: f32) -> Self {
        Self::with_style(Style {
            flex_grow: grow,
            flex_shrink: 0.0,
            flex_basis: Dimension::length(0.0),
            ..Style::default()
        })
    }

    /// Space of `width` by `height` pixels that does not shrink.
    pub fn fixed(width: f32, height: f32) -> Self {
        Self::with_style(Style {
            size: Size {
                width: Dimension::length(width),
                height: Dimension::length(height),
            },
            flex_shrink: 0.0,
            ..Style::default()
        })
    }

    fn with_style(style: Style) -> Self {
        Self {
            rect: LaidOut::default(),
            style,
            message: PhantomData,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{AnyComponent, KOBO_SCREENS, Stack};

    fn screen(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn child_rects(node: &dyn AnyComponent) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        node.for_each_child_ref(&mut |child: &dyn AnyComponent| rects.push(*child.rect()));
        rects
    }

    fn width(rect: &Rectangle) -> i32 {
        rect.max.x - rect.min.x
    }

    fn height(rect: &Rectangle) -> i32 {
        rect.max.y - rect.min.y
    }

    #[tokio::test]
    async fn grow_spacers_share_the_free_height_in_proportion() {
        let mut context = create_test_context().await;
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let fixed = screen_height / 10;
            let mut stack: Stack<()> = Stack::column()
                .child(Spacer::grow(1.0))
                .child(Spacer::fixed(10.0, fixed as f32))
                .child(Spacer::grow(2.0));

            Layout::new()
                .compute(
                    &mut stack,
                    screen(screen_width, screen_height),
                    &mut context,
                )
                .expect("layout succeeds");

            let rects = child_rects(&stack);
            let free = screen_height - fixed;
            assert_eq!(rects.len(), 3);
            assert!((height(&rects[0]) - free / 3).abs() <= 1);
            assert_eq!(height(&rects[1]), fixed);
            assert_eq!(rects[1].min.y, rects[0].max.y);
            assert_eq!(rects[2].min.y, rects[1].max.y);
            assert_eq!(rects[2].max.y, screen_height);
        }
    }

    #[tokio::test]
    async fn fixed_spacer_keeps_its_size_when_the_row_overflows() {
        let mut context = create_test_context().await;
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let size = screen_width * 3 / 4;
            let mut stack: Stack<()> = Stack::row()
                .child(Spacer::fixed(size as f32, 20.0))
                .child(Spacer::fixed(size as f32, 20.0));

            Layout::new()
                .compute(
                    &mut stack,
                    screen(screen_width, screen_height),
                    &mut context,
                )
                .expect("layout succeeds");

            let rects = child_rects(&stack);
            assert_eq!(width(&rects[0]), size);
            assert_eq!(width(&rects[1]), size);
            assert_eq!(height(&rects[0]), 20);
            assert_eq!(rects[1].min.x, rects[0].max.x);
        }
    }
}
