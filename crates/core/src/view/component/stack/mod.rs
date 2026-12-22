//! A short-lived flex layout builder for borrowed children.
//!
//! A stack draws nothing and handles no event. It places the children of the
//! component that builds it, as one taffy node inside that component's node.
//! Children keep their own output types and handlers; a stack only describes
//! their geometry.
//!
//! ```ignore
//! let buttons = Stack::row([
//!     node(&self.cancel),
//!     node(&self.save),
//! ])
//! .gap(em);
//! ```

use taffy::{AlignItems, FlexDirection, JustifyContent, LengthPercentage, Rect, Size, Style};

use super::Node;

/// A flex arrangement of nodes borrowed from one component.
pub struct Stack<'a> {
    style: Style,
    children: Vec<Node<'a>>,
}

impl<'a> Stack<'a> {
    /// An arrangement whose children run from left to right.
    pub fn row(children: impl IntoIterator<Item = Node<'a>>) -> Self {
        Self::with_direction(FlexDirection::Row, children)
    }

    /// An arrangement whose children run from top to bottom.
    pub fn column(children: impl IntoIterator<Item = Node<'a>>) -> Self {
        Self::with_direction(FlexDirection::Column, children)
    }

    /// Appends a node, after the nodes added before it.
    pub fn child(mut self, child: impl Into<Node<'a>>) -> Self {
        self.children.push(child.into());
        self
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

    /// Replaces the style that places the stack and lays its children out:
    /// sizes, margins, padding, gap, alignment and growth. The direction chosen
    /// by [`Stack::row`] or [`Stack::column`] is kept whatever
    /// `style.flex_direction` says. Call this before [`Stack::gap`],
    /// [`Stack::padding`], [`Stack::align_items`] and
    /// [`Stack::justify_content`], which edit the style it sets.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = Style {
            flex_direction: self.style.flex_direction,
            ..style
        };
        self
    }

    fn with_direction(
        direction: FlexDirection,
        children: impl IntoIterator<Item = Node<'a>>,
    ) -> Self {
        Self {
            style: Style {
                flex_direction: direction,
                ..Style::default()
            },
            children: children.into_iter().collect(),
        }
    }
}

impl<'a> From<Stack<'a>> for Node<'a> {
    fn from(stack: Stack<'a>) -> Self {
        Node::stack(stack.style, stack.children)
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use taffy::Dimension;

    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::gesture::GestureEvent;
    use crate::view::Event;
    use crate::view::component::layout::Layout;
    use crate::view::component::{
        AnyComponent, Button, Component, Content, Ctx, KOBO_SCREENS, LaidOut, Tapped, dispatch,
        node, spacer,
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

    fn width(rect: &Rectangle) -> i32 {
        rect.max.x - rect.min.x
    }

    fn height(rect: &Rectangle) -> i32 {
        rect.max.y - rect.min.y
    }

    fn fill() -> Style {
        Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::percent(1.0),
            },
            ..Style::default()
        }
    }

    #[derive(crate::view::component::Component)]
    #[component(output = Infallible)]
    struct Fixed {
        #[rect]
        rect: LaidOut,
        #[style]
        style: Style,
    }

    impl Fixed {
        fn new(width: f32, height: f32) -> Self {
            Self {
                rect: LaidOut::default(),
                style: Style {
                    size: Size {
                        width: Dimension::length(width),
                        height: Dimension::length(height),
                    },
                    ..Style::default()
                },
            }
        }

        fn grow(grow: f32) -> Self {
            Self {
                rect: LaidOut::default(),
                style: Style {
                    flex_grow: grow,
                    size: Size {
                        width: Dimension::percent(1.0),
                        height: Dimension::auto(),
                    },
                    ..Style::default()
                },
            }
        }
    }

    /// An owner whose layout is the stack under test.
    #[derive(crate::view::component::Component)]
    struct StackOwner {
        #[rect]
        rect: LaidOut,
        #[child]
        children: Vec<Fixed>,
        direction: FlexDirection,
        gap: Option<f32>,
        padding: Option<f32>,
        style: Option<Style>,
    }

    impl StackOwner {
        fn new(direction: FlexDirection, children: Vec<Fixed>) -> Self {
            Self {
                rect: LaidOut::default(),
                children,
                direction,
                gap: None,
                padding: None,
                style: None,
            }
        }

        fn gap(mut self, gap: f32) -> Self {
            self.gap = Some(gap);
            self
        }

        fn padding(mut self, padding: f32) -> Self {
            self.padding = Some(padding);
            self
        }

        fn with_style(mut self, style: Style) -> Self {
            self.style = Some(style);
            self
        }

        fn rects(&self) -> Vec<Rectangle> {
            self.children
                .iter()
                .map(|child| *child.rect.get())
                .collect()
        }
    }

    impl Component for StackOwner {
        type Output = ();

        fn layout(&self) -> Node<'_> {
            let nodes: Vec<Node<'_>> = self.children.iter().map(|child| node(child)).collect();
            let mut stack = match self.direction {
                FlexDirection::Column | FlexDirection::ColumnReverse => Stack::column(nodes),
                FlexDirection::Row | FlexDirection::RowReverse => Stack::row(nodes),
            };
            stack = stack.with_style(self.style.clone().unwrap_or_else(fill));
            if let Some(gap) = self.gap {
                stack = stack.gap(gap);
            }
            if let Some(padding) = self.padding {
                stack = stack.padding(padding);
            }
            stack.into()
        }
    }

    #[tokio::test]
    async fn row_places_children_from_left_to_right_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut owner = StackOwner::new(
                FlexDirection::Row,
                vec![
                    Fixed::new(10.0, 5.0),
                    Fixed::new(20.0, 5.0),
                    Fixed::new(30.0, 5.0),
                ],
            );

            lay_out(&mut owner, screen_width, screen_height).await;

            let rects = owner.rects();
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
            let mut owner = StackOwner::new(
                FlexDirection::Column,
                vec![
                    Fixed::new(5.0, 10.0),
                    Fixed::new(5.0, 20.0),
                    Fixed::new(5.0, 30.0),
                ],
            );

            lay_out(&mut owner, screen_width, screen_height).await;

            let rects = owner.rects();
            assert_eq!(
                rects.iter().map(|r| r.min.y).collect::<Vec<_>>(),
                [0, 10, 30]
            );
            assert_eq!(rects.iter().map(height).collect::<Vec<_>>(), [10, 20, 30]);
        }
    }

    #[tokio::test]
    async fn gap_separates_neighbouring_children() {
        let mut owner = StackOwner::new(
            FlexDirection::Column,
            vec![
                Fixed::new(5.0, 10.0),
                Fixed::new(5.0, 10.0),
                Fixed::new(5.0, 10.0),
            ],
        )
        .gap(5.0);

        lay_out(&mut owner, 758, 1024).await;

        let rects = owner.rects();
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
            let mut owner =
                StackOwner::new(FlexDirection::Column, vec![Fixed::grow(1.0)]).padding(12.0);

            lay_out(&mut owner, screen_width, screen_height).await;

            let rect = owner.rects().remove(0);
            assert_eq!(rect.min, Point::new(12, 12));
            assert_eq!(rect.max, Point::new(screen_width - 12, screen_height - 12));
        }
    }

    #[tokio::test]
    async fn children_stay_inside_the_stack_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut owner = StackOwner::new(
                FlexDirection::Column,
                vec![Fixed::grow(1.0), Fixed::new(40.0, 30.0), Fixed::grow(2.0)],
            )
            .gap(4.0)
            .padding(10.0);

            lay_out(&mut owner, screen_width, screen_height).await;

            let root = *owner.rect.get();
            assert_eq!(root, screen(screen_width, screen_height));
            for child in owner.rects() {
                assert!(child.min.x >= root.min.x + 10);
                assert!(child.min.y >= root.min.y + 10);
                assert!(child.max.x <= root.max.x - 10);
                assert!(child.max.y <= root.max.y - 10);
            }
        }
    }

    #[tokio::test]
    async fn with_style_keeps_the_stack_direction() {
        let mut owner = StackOwner::new(
            FlexDirection::Row,
            vec![Fixed::new(10.0, 5.0), Fixed::new(20.0, 5.0)],
        )
        .with_style(Style {
            flex_direction: FlexDirection::Column,
            padding: Rect {
                left: LengthPercentage::length(7.0),
                right: LengthPercentage::length(0.0),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..Style::default()
        });

        lay_out(&mut owner, 758, 1024).await;

        let rects = owner.rects();
        assert_eq!(rects.iter().map(|r| r.min.x).collect::<Vec<_>>(), [7, 17]);
        assert!(rects.iter().all(|r| r.min.y == rects[0].min.y));
    }

    #[derive(crate::view::component::Component)]
    struct SplitOwner {
        #[rect]
        rect: LaidOut,
        #[child]
        child: Fixed,
        direction: FlexDirection,
    }

    impl Component for SplitOwner {
        type Output = ();

        fn layout(&self) -> Node<'_> {
            let children = [spacer(1.0), node(&self.child), spacer(2.0)];
            match self.direction {
                FlexDirection::Column | FlexDirection::ColumnReverse => {
                    Stack::column(children).with_style(fill()).into()
                }
                FlexDirection::Row | FlexDirection::RowReverse => {
                    Stack::row(children).with_style(fill()).into()
                }
            }
        }
    }

    #[tokio::test]
    async fn flexible_space_splits_one_to_two_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            for direction in [FlexDirection::Column, FlexDirection::Row] {
                let mut owner = SplitOwner {
                    rect: LaidOut::default(),
                    child: Fixed::new(40.0, 40.0),
                    direction,
                };

                lay_out(&mut owner, screen_width, screen_height).await;

                let rect = *owner.child.rect.get();
                let (before, after, extent) = match direction {
                    FlexDirection::Column | FlexDirection::ColumnReverse => {
                        (rect.min.y, screen_height - rect.max.y, screen_height - 40)
                    }
                    FlexDirection::Row | FlexDirection::RowReverse => {
                        (rect.min.x, screen_width - rect.max.x, screen_width - 40)
                    }
                };
                let share = extent as f32 / 3.0;

                assert!((before as f32 - share).abs() <= 1.0);
                assert!((after as f32 - 2.0 * share).abs() <= 1.0);
            }
        }
    }

    #[derive(Clone, Copy)]
    enum Arrangement {
        Nested,
        Different,
    }

    #[derive(crate::view::component::Component)]
    struct TapOwner {
        #[rect]
        rect: LaidOut,
        #[child(on = Self::on_tap)]
        button: Button,
        arrangement: Arrangement,
        taps: usize,
    }

    impl TapOwner {
        fn new(arrangement: Arrangement) -> Self {
            Self {
                rect: LaidOut::default(),
                button: Button::new(Content::Text("Save".to_owned())).with_style(fill_button()),
                arrangement,
                taps: 0,
            }
        }

        async fn on_tap(&mut self, _: Tapped, ctx: &mut Ctx<u32>) {
            self.taps += 1;
            ctx.emit(self.taps as u32);
        }

        fn button_centre(&self) -> Point {
            let rect = AnyComponent::rect(&self.button);
            Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
        }
    }

    fn fill_button() -> Style {
        Style {
            size: Size {
                width: Dimension::length(100.0),
                height: Dimension::length(50.0),
            },
            ..Style::default()
        }
    }

    impl Component for TapOwner {
        type Output = u32;

        fn layout(&self) -> Node<'_> {
            let content: Node<'_> = node(&self.button);
            match self.arrangement {
                Arrangement::Nested => {
                    let inner: Node<'_> = Stack::column([content])
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .into();
                    let second: Node<'_> = Stack::row([inner])
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .into();
                    let third: Node<'_> = Stack::column([second])
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .into();
                    let fourth: Node<'_> = Stack::row([third])
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .into();
                    Stack::column([fourth])
                        .with_style(fill())
                        .align_items(AlignItems::CENTER)
                        .justify_content(JustifyContent::CENTER)
                        .into()
                }
                Arrangement::Different => Stack::row([content])
                    .with_style(fill())
                    .align_items(AlignItems::CENTER)
                    .justify_content(JustifyContent::CENTER)
                    .into(),
            }
        }
    }

    fn tap(point: Point) -> Event {
        Event::Gesture(GestureEvent::Tap(point))
    }

    #[tokio::test]
    async fn button_in_five_nested_stacks_reaches_the_owner_handler() {
        let mut owner = TapOwner::new(Arrangement::Nested);

        lay_out(&mut owner, 758, 1024).await;
        let centre = owner.button_centre();
        let mut ctx = Ctx::new();

        let handled = dispatch(&mut owner, &tap(centre), &mut ctx).await;

        assert!(handled);
        assert_eq!(owner.taps, 1);
        assert_eq!(ctx.outputs, vec![1]);
    }

    #[tokio::test]
    async fn owner_handler_is_unchanged_when_the_arrangement_changes() {
        let mut owner = TapOwner::new(Arrangement::Nested);

        lay_out(&mut owner, 758, 1024).await;
        let centre = owner.button_centre();
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut owner, &tap(centre), &mut ctx).await);
        assert_eq!(owner.taps, 1);
        assert_eq!(ctx.outputs, vec![1]);

        owner.arrangement = Arrangement::Different;
        lay_out(&mut owner, 758, 1024).await;
        let centre = owner.button_centre();
        let mut ctx = Ctx::new();

        assert!(dispatch(&mut owner, &tap(centre), &mut ctx).await);
        assert_eq!(owner.taps, 2);
        assert_eq!(ctx.outputs, vec![2]);
    }
}
