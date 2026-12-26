//! A rounded panel that surrounds sibling components.
//!
//! The frame fills its own rectangle with a fill colour and a rounded border.
//! The border takes room from the frame's edges, so the components it surrounds
//! are laid out inside the straight parts of the border. The corners are not
//! reserved: the curve reaches further in than the border is thick, so content
//! that paints into a corner covers it. Give such content padding, or a matching
//! rounded corner as the close button of [`TitleBar`](super::TitleBar) has. The
//! corner radius and border thickness default to the values for the device's
//! dpi, and the builders override them.
//!
//! A frame is declared before the fields it surrounds, because painting follows
//! field order.
//!
//! ```ignore
//! impl Component for Panel {
//!     fn layout(&self) -> Node<'_> {
//!         self.frame.around(Stack::column([node(&self.body)]))
//!     }
//! }
//! ```

use std::convert::Infallible;

use taffy::{LengthPercentage, Rect, Style};

use crate::color::{BLACK, Color, WHITE};
use crate::device::AppContext;
use crate::geom::{BorderSpec, CornerSpec};
use crate::unit::scale_by_dpi;
use crate::view::{BORDER_RADIUS_MEDIUM, THICKNESS_LARGE};

use super::{Component, LaidOut, Node};

/// A rounded, bordered panel around sibling components.
#[derive(crate::view::component::Component)]
pub struct Frame {
    #[rect]
    rect: LaidOut,
    corner_radius: i32,
    border_thickness: u16,
    border_color: Color,
    fill: Color,
    style: Style,
}

impl Frame {
    /// A frame whose corner radius and border thickness suit `dpi`, with a
    /// black border on a white fill.
    pub fn new(dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            corner_radius: scale_by_dpi(BORDER_RADIUS_MEDIUM, dpi) as i32,
            border_thickness: scale_by_dpi(THICKNESS_LARGE, dpi) as u16,
            border_color: BLACK,
            fill: WHITE,
            style: Style::default(),
        }
    }

    /// Sets the radius of the four corners, in pixels.
    pub fn corner_radius(mut self, radius: i32) -> Self {
        self.corner_radius = radius;
        self
    }

    /// Sets the border thickness in pixels. Surrounded components are inset by
    /// this amount on every side.
    pub fn border_thickness(mut self, thickness: u16) -> Self {
        self.border_thickness = thickness;
        self
    }

    /// Sets the colour of the border.
    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = color;
        self
    }

    /// Sets the colour of the area inside the border.
    pub fn fill(mut self, color: Color) -> Self {
        self.fill = color;
        self
    }

    /// Replaces the style that places the frame in its owner, such as margins,
    /// padding and sizes. The border is always the frame's own border thickness:
    /// any border in `style` is overwritten.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Makes the frame's taffy node the parent of `content`. The owner declares
    /// the frame before the components `content` borrows, so the frame paints
    /// first.
    pub fn around<'a>(&'a self, content: impl Into<Node<'a>>) -> Node<'a> {
        Node::wrap(self, content.into())
    }
}

impl Component for Frame {
    type Output = Infallible;

    fn render(&self, context: &mut AppContext) {
        let (fb, _) = context.framebuffer_with_dpi();
        fb.draw_rounded_rectangle_with_border(
            &self.rect,
            &CornerSpec::Uniform(self.corner_radius),
            &BorderSpec {
                thickness: self.border_thickness,
                color: self.border_color,
            },
            &self.fill,
        );
    }

    fn style(&self) -> Style {
        let thickness = f32::from(self.border_thickness);
        Style {
            border: Rect {
                left: LengthPercentage::length(thickness),
                right: LengthPercentage::length(thickness),
                top: LengthPercentage::length(thickness),
                bottom: LengthPercentage::length(thickness),
            },
            ..self.style.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use taffy::{Dimension, Size};

    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::device::DeviceHardware as _;
    use crate::geom::{Point, Rectangle};
    use crate::gesture::GestureEvent;
    use crate::view::Event;
    use crate::view::component::layout::Layout;
    use crate::view::component::{
        AnyComponent, Button, Content, Ctx, KOBO_SCREENS, Tapped, dispatch, node,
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

    fn full_size() -> Style {
        Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::percent(1.0),
            },
            ..Style::default()
        }
    }

    #[derive(crate::view::component::Component)]
    struct Fill {
        #[rect]
        rect: LaidOut,
    }

    impl Component for Fill {
        type Output = Infallible;

        fn render(&self, context: &mut AppContext) {
            let (fb, _) = context.framebuffer_with_dpi();
            fb.draw_rectangle(self.rect.get(), BLACK);
        }

        fn style(&self) -> Style {
            full_size()
        }
    }

    #[derive(crate::view::component::Component)]
    struct FrameOwner {
        #[rect]
        rect: LaidOut,
        #[child]
        frame: Frame,
        #[child]
        content: Fill,
    }

    impl Component for FrameOwner {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            self.frame.around(node(&self.content))
        }
    }

    fn owner(border: u16) -> FrameOwner {
        FrameOwner {
            rect: LaidOut::default(),
            frame: Frame::new(160)
                .border_thickness(border)
                .with_style(full_size()),
            content: Fill {
                rect: LaidOut::default(),
            },
        }
    }

    #[test]
    fn defaults_follow_the_dpi() {
        let frame = Frame::new(300);

        assert_eq!(
            frame.corner_radius,
            scale_by_dpi(BORDER_RADIUS_MEDIUM, 300) as i32
        );
        assert_eq!(
            frame.border_thickness,
            scale_by_dpi(THICKNESS_LARGE, 300) as u16
        );
        assert_eq!(frame.border_color, BLACK);
        assert_eq!(frame.fill, WHITE);
    }

    #[tokio::test]
    async fn content_is_inset_by_the_border_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut owner = owner(4);

            lay_out(&mut owner, screen_width, screen_height).await;

            assert_eq!(*owner.frame.rect.get(), screen(screen_width, screen_height));
            assert_eq!(owner.content.rect.min, Point::new(4, 4));
            assert_eq!(
                owner.content.rect.max,
                Point::new(screen_width - 4, screen_height - 4)
            );
        }
    }

    #[tokio::test]
    async fn frame_paints_before_its_content() {
        let mut context = create_test_context().await;
        let mut owner = owner(4);
        owner.frame = Frame::new(160)
            .border_thickness(4)
            .corner_radius(0)
            .border_color(Color::Gray(100))
            .with_style(full_size());
        lay_out(&mut owner, 400, 300).await;

        render_tree_for(&owner, &mut context);

        let fb = context.device.framebuffer();
        assert_eq!(fb.get_pixel(200, 1), Color::Gray(100));
        assert_eq!(fb.get_pixel(200, 150), BLACK);
    }

    fn render_tree_for(owner: &FrameOwner, context: &mut crate::device::AppContext) {
        let dirty = screen(400, 300);
        crate::view::component::render_tree(owner, context, &dirty);
    }

    #[tokio::test]
    async fn with_style_keeps_the_margin_and_forces_the_border() {
        let edge = LengthPercentage::length(99.0);
        let margin = taffy::LengthPercentageAuto::length(12.0);
        let frame = Frame::new(160).border_thickness(4).with_style(Style {
            border: Rect {
                left: edge,
                right: edge,
                top: edge,
                bottom: edge,
            },
            margin: Rect {
                left: margin,
                right: margin,
                top: margin,
                bottom: margin,
            },
            ..Style::default()
        });

        let style = Component::style(&frame);

        assert_eq!(style.margin.left, margin);
        assert_eq!(style.border.left, LengthPercentage::length(4.0));
        assert_eq!(style.border.bottom, LengthPercentage::length(4.0));
    }

    #[derive(crate::view::component::Component)]
    struct TapOwner {
        #[rect]
        rect: LaidOut,
        #[child]
        frame: Frame,
        #[child(on = Self::on_tap)]
        content: Button,
        taps: usize,
    }

    impl TapOwner {
        fn new() -> Self {
            Self {
                rect: LaidOut::default(),
                frame: Frame::new(160).border_thickness(12).with_style(Style {
                    size: Size {
                        width: Dimension::length(200.0),
                        height: Dimension::length(200.0),
                    },
                    ..Style::default()
                }),
                content: Button::new(Content::Text("Save".to_owned())).with_style(Style {
                    size: Size {
                        width: Dimension::length(100.0),
                        height: Dimension::length(60.0),
                    },
                    ..Style::default()
                }),
                taps: 0,
            }
        }

        async fn on_tap(&mut self, _: Tapped, ctx: &mut Ctx<u32>) {
            self.taps += 1;
            ctx.emit(self.taps as u32);
        }
    }

    impl Component for TapOwner {
        type Output = u32;

        fn layout(&self) -> Node<'_> {
            self.frame.around(node(&self.content))
        }
    }

    fn tap(point: Point) -> Event {
        Event::Gesture(GestureEvent::Tap(point))
    }

    #[tokio::test]
    async fn tap_on_content_reaches_the_owner_handler() {
        let mut owner = TapOwner::new();

        lay_out(&mut owner, 758, 1024).await;
        let rect = AnyComponent::rect(&owner.content);
        let centre = Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2);
        let mut ctx = Ctx::new();

        let handled = dispatch(&mut owner, &tap(centre), &mut ctx).await;

        assert!(handled);
        assert_eq!(owner.taps, 1);
        assert_eq!(ctx.outputs, vec![1]);
    }

    #[tokio::test]
    async fn tap_on_the_border_does_not_reach_the_owner_handler() {
        let mut owner = TapOwner::new();

        lay_out(&mut owner, 758, 1024).await;
        let mut ctx = Ctx::new();

        let handled = dispatch(&mut owner, &tap(Point::new(2, 2)), &mut ctx).await;

        assert!(!handled);
        assert_eq!(owner.taps, 0);
        assert!(ctx.outputs.is_empty());
    }
}
