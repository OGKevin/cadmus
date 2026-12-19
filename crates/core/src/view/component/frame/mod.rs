//! A rounded panel that draws a border around one child.
//!
//! The frame fills its own rectangle with a fill colour and a rounded border.
//! The border takes room from the frame's edges, so the child is laid out inside
//! the border and never covers it. The corner radius and border thickness default
//! to the values for the device's dpi, and the builders override them.
//!
//! ```ignore
//! let panel = Frame::new(dpi)
//!     .fill(WHITE)
//!     .child(Stack::column().padding(em).child(body));
//! ```

use taffy::{LengthPercentage, Rect, Style};

use crate::color::{BLACK, Color, WHITE};
use crate::device::AppContext;
use crate::geom::{BorderSpec, CornerSpec};
use crate::unit::scale_by_dpi;
use crate::view::{BORDER_RADIUS_MEDIUM, THICKNESS_LARGE};

use super::{Children, Component, Element, LaidOut};

/// A rounded, bordered panel around one optional child of message type `M`.
#[derive(crate::view::component::Component)]
pub struct Frame<M> {
    #[rect]
    rect: LaidOut,
    #[child]
    child: Option<Element<M>>,
    corner_radius: i32,
    border_thickness: u16,
    border_color: Color,
    fill: Color,
    style: Style,
}

impl<M: 'static> Frame<M> {
    /// An empty frame whose corner radius and border thickness suit `dpi`, with
    /// a black border on a white fill.
    pub fn new(dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            child: None,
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

    /// Sets the border thickness in pixels. The child is inset by this amount on
    /// every side.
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

    /// Sets the child, replacing any child set before.
    pub fn child<C>(mut self, child: C) -> Self
    where
        C: Component<Message = M> + Children<M> + 'static,
    {
        self.child = Some(Element::new(child));
        self
    }

    /// Sets the child, whose messages are converted to `M` by `f`, replacing any
    /// child set before.
    pub fn child_map<C, F>(mut self, component: C, f: F) -> Self
    where
        C: Component + Children<<C as Component>::Message> + 'static,
        F: Fn(<C as Component>::Message) -> M + 'static,
    {
        self.child = Some(Element::map(component, f));
        self
    }

    /// Replaces the style that places the frame in its parent, such as margins,
    /// padding and sizes. The border is always the frame's own border thickness:
    /// any border in `style` is overwritten.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
}

impl<M> Component for Frame<M> {
    type Message = M;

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
        node.for_each_child_ref(&mut |child: &dyn AnyComponent| {
            rects.push(*AnyComponent::rect(child))
        });
        rects
    }

    #[test]
    fn defaults_follow_the_dpi() {
        let frame: Frame<()> = Frame::new(300);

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
    async fn child_is_inset_by_the_border_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut frame: Frame<()> = Frame::new(160).border_thickness(4).child(Spacer::grow(1.0));

            lay_out(&mut frame, screen_width, screen_height).await;

            let rects = child_rects(&frame);
            assert_eq!(rects.len(), 1);
            assert_eq!(rects[0].min, Point::new(4, 4));
            assert_eq!(
                rects[0].max,
                Point::new(screen_width - 4, screen_height - 4)
            );
        }
    }

    #[tokio::test]
    async fn child_message_reaches_the_parent_unchanged() {
        let mut frame: Frame<u8> =
            Frame::new(160).child(Button::new(Content::Text("Save".to_owned()), 7u8));

        lay_out(&mut frame, 758, 1024).await;

        let rect = child_rects(&frame)[0];
        let centre = Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2);
        let mut ctx = Ctx::new();

        let handled = dispatch(
            &mut frame,
            &Event::Gesture(GestureEvent::Tap(centre)),
            &mut ctx,
        )
        .await;

        assert!(handled);
        assert_eq!(ctx.messages, vec![7]);
    }

    #[test]
    fn with_style_keeps_the_margin_and_forces_the_border() {
        let edge = LengthPercentage::length(99.0);
        let margin = taffy::LengthPercentageAuto::length(12.0);
        let frame: Frame<()> = Frame::new(160).border_thickness(4).with_style(Style {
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
}
