//! A flex container that lays its children out in a row or a column.
//!
//! The stack draws nothing and handles no event itself. Its children are taffy
//! nodes, so their rectangles come from the flex style of the stack and from
//! each child's own size. Messages pass through unchanged: a child whose
//! message type is `M` emits `M`, and the parent's `update` receives it as is.
//!
//! ```ignore
//! let buttons = Stack::row()
//!     .gap(em)
//!     .child(Button::new(Content::Text("Cancel".to_owned()), Msg::Cancel))
//!     .child(Button::new(Content::Text("Save".to_owned()), Msg::Save));
//! ```

use taffy::{AlignItems, FlexDirection, JustifyContent, LengthPercentage, Rect, Size, Style};

use super::{Children, Component, Element, LaidOut};

/// A flex container of children that all emit the message type `M`.
#[derive(crate::view::component::Component)]
#[component(message = M)]
pub struct Stack<M> {
    #[rect]
    rect: LaidOut,
    #[child]
    children: Vec<Element<M>>,
    #[style]
    style: Style,
}

impl<M: 'static> Stack<M> {
    /// An empty stack whose children run from left to right.
    pub fn row() -> Self {
        Self::with_direction(FlexDirection::Row)
    }

    /// An empty stack whose children run from top to bottom.
    pub fn column() -> Self {
        Self::with_direction(FlexDirection::Column)
    }

    /// Sets the space between neighbouring children, in pixels, on both axes.
    pub fn gap(mut self, gap: f32) -> Self {
        let gap = LengthPercentage::length(gap);
        self.style.gap = Size {
            width: gap,
            height: gap,
        };
        self
    }

    /// Sets the space between the stack's edges and its children, in pixels, on
    /// all four sides.
    pub fn padding(mut self, padding: f32) -> Self {
        let padding = LengthPercentage::length(padding);
        self.style.padding = Rect {
            left: padding,
            right: padding,
            top: padding,
            bottom: padding,
        };
        self
    }

    /// Aligns the children across the axis perpendicular to the stack's direction.
    pub fn align_items(mut self, align: AlignItems) -> Self {
        self.style.align_items = align;
        self
    }

    /// Distributes the children along the stack's direction.
    pub fn justify_content(mut self, justify: JustifyContent) -> Self {
        self.style.justify_content = justify;
        self
    }

    /// Appends a child, after the children added before it.
    pub fn child<C>(mut self, child: C) -> Self
    where
        C: Component<Message = M> + Children<M> + 'static,
    {
        self.children.push(Element::new(child));
        self
    }

    /// Appends a child whose messages are converted to `M` by `f`.
    pub fn child_map<C, F>(mut self, component: C, f: F) -> Self
    where
        C: Component + Children<<C as Component>::Message> + 'static,
        F: Fn(<C as Component>::Message) -> M + 'static,
    {
        self.children.push(Element::map(component, f));
        self
    }

    /// Appends an element that already emits `M`, after the children added before it.
    pub fn child_element(mut self, element: Element<M>) -> Self {
        self.children.push(element);
        self
    }

    /// Replaces the style that places the stack in its parent and lays its
    /// children out: sizes, margins, padding, gap, alignment and growth. The
    /// direction chosen by [`Stack::row`] or [`Stack::column`] is kept whatever
    /// `style.flex_direction` says, so callers never repeat it. Call it before
    /// [`Stack::gap`], [`Stack::padding`], [`Stack::align_items`] and
    /// [`Stack::justify_content`], which edit the style it sets.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = Style {
            flex_direction: self.style.flex_direction,
            ..style
        };
        self
    }

    fn with_direction(direction: FlexDirection) -> Self {
        Self {
            rect: LaidOut::default(),
            children: Vec::new(),
            style: Style {
                flex_direction: direction,
                ..Style::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::gesture::GestureEvent;
    use crate::view::Event;
    use crate::view::component::layout::Layout;
    use crate::view::component::{
        AnyComponent, Button, Content, Ctx, KOBO_SCREENS, Spacer, dispatch,
    };

    fn screen(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    async fn lay_out(root: &mut dyn AnyComponent, width: i32, height: i32) {
        let mut context = create_test_context().await;
        Layout::new()
            .compute(root, screen(width, height), &mut context)
            .expect("layout succeeds");
    }

    fn child_rects(node: &dyn AnyComponent) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        node.for_each_child_ref(&mut |child: &dyn AnyComponent| rects.push(*child.rect()));
        rects
    }

    fn root_rect(node: &dyn AnyComponent) -> Rectangle {
        *node.rect()
    }

    fn width(rect: &Rectangle) -> i32 {
        rect.max.x - rect.min.x
    }

    fn height(rect: &Rectangle) -> i32 {
        rect.max.y - rect.min.y
    }

    #[tokio::test]
    async fn row_places_children_from_left_to_right_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut stack: Stack<()> = Stack::row()
                .child(Spacer::fixed(10.0, 5.0))
                .child(Spacer::fixed(20.0, 5.0))
                .child(Spacer::fixed(30.0, 5.0));

            lay_out(&mut stack, screen_width, screen_height).await;

            let rects = child_rects(&stack);
            assert_eq!(
                rects.iter().map(|r| r.min.x).collect::<Vec<_>>(),
                [0, 10, 30]
            );
            assert_eq!(rects.iter().map(width).collect::<Vec<_>>(), [10, 20, 30]);
            assert!(rects.iter().all(|r| r.min.y == 0));
        }
    }

    #[tokio::test]
    async fn column_places_children_from_top_to_bottom_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut stack: Stack<()> = Stack::column()
                .child(Spacer::fixed(5.0, 10.0))
                .child(Spacer::fixed(5.0, 20.0))
                .child(Spacer::fixed(5.0, 30.0));

            lay_out(&mut stack, screen_width, screen_height).await;

            let rects = child_rects(&stack);
            assert_eq!(
                rects.iter().map(|r| r.min.y).collect::<Vec<_>>(),
                [0, 10, 30]
            );
            assert_eq!(rects.iter().map(height).collect::<Vec<_>>(), [10, 20, 30]);
        }
    }

    #[tokio::test]
    async fn gap_separates_neighbouring_children() {
        let mut stack: Stack<()> = Stack::column()
            .gap(5.0)
            .child(Spacer::fixed(5.0, 10.0))
            .child(Spacer::fixed(5.0, 10.0))
            .child(Spacer::fixed(5.0, 10.0));

        lay_out(&mut stack, 758, 1024).await;

        let rects = child_rects(&stack);
        assert_eq!(
            rects.iter().map(|r| r.min.y).collect::<Vec<_>>(),
            [0, 15, 30]
        );
    }

    #[tokio::test]
    async fn padding_insets_children_from_every_edge_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut stack: Stack<()> = Stack::column().padding(12.0).child(Spacer::grow(1.0));

            lay_out(&mut stack, screen_width, screen_height).await;

            let rects = child_rects(&stack);
            assert_eq!(rects[0].min, Point::new(12, 12));
            assert_eq!(
                rects[0].max,
                Point::new(screen_width - 12, screen_height - 12)
            );
        }
    }

    #[tokio::test]
    async fn children_stay_inside_the_stack_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut stack: Stack<()> = Stack::column()
                .gap(4.0)
                .padding(10.0)
                .child(Spacer::grow(1.0))
                .child(Spacer::fixed(40.0, 30.0))
                .child(Spacer::grow(2.0));

            lay_out(&mut stack, screen_width, screen_height).await;

            let root = root_rect(&stack);
            assert_eq!(root, screen(screen_width, screen_height));
            for child in child_rects(&stack) {
                assert!(child.min.x >= root.min.x + 10);
                assert!(child.min.y >= root.min.y + 10);
                assert!(child.max.x <= root.max.x - 10);
                assert!(child.max.y <= root.max.y - 10);
            }
        }
    }

    #[tokio::test]
    async fn child_message_reaches_the_parent_unchanged() {
        let mut stack: Stack<u8> =
            Stack::row().child(Button::new(Content::Text("Save".to_owned()), 7u8));

        lay_out(&mut stack, 758, 1024).await;

        let rect = child_rects(&stack)[0];
        let centre = Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2);
        let mut ctx = Ctx::new();

        let handled = dispatch(
            &mut stack,
            &Event::Gesture(GestureEvent::Tap(centre)),
            &mut ctx,
        )
        .await;

        assert!(handled);
        assert_eq!(ctx.messages, vec![7]);
    }

    #[tokio::test]
    async fn child_map_converts_the_child_message() {
        let mut stack: Stack<u32> = Stack::row().child_map(
            Button::new(Content::Text("Save".to_owned()), 7u8),
            |message: u8| u32::from(message) + 100,
        );

        lay_out(&mut stack, 758, 1024).await;

        let rect = child_rects(&stack)[0];
        let centre = Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2);
        let mut ctx = Ctx::new();

        let handled = dispatch(
            &mut stack,
            &Event::Gesture(GestureEvent::Tap(centre)),
            &mut ctx,
        )
        .await;

        assert!(handled);
        assert_eq!(ctx.messages, vec![107]);
    }

    #[tokio::test]
    async fn with_style_keeps_the_stack_direction() {
        let mut stack: Stack<()> = Stack::row()
            .with_style(Style {
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: LengthPercentage::length(7.0),
                    right: LengthPercentage::length(0.0),
                    top: LengthPercentage::length(0.0),
                    bottom: LengthPercentage::length(0.0),
                },
                ..Style::default()
            })
            .child(Spacer::fixed(10.0, 5.0))
            .child(Spacer::fixed(20.0, 5.0));

        lay_out(&mut stack, 758, 1024).await;

        let rects = child_rects(&stack);
        assert_eq!(rects.iter().map(|r| r.min.x).collect::<Vec<_>>(), [7, 17]);
        assert!(rects.iter().all(|r| r.min.y == rects[0].min.y));
    }
}
