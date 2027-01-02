//! A title bar: a centred title with a close button inside its top-right corner.
//!
//! The bar is one row as tall as the small bar height for the dpi. The title is
//! the only child in flow, so it is centred in the row. The close button is
//! absolutely positioned inside the bar, so it does not move the title. The
//! title keeps the button's width free on both sides, and is cut off when it
//! does not fit between them.
//!
//! ```ignore
//! let bar = TitleBar::new(fl!("frontlight-title"), dpi);
//! let window = Stack::column([node(&bar), body]);
//! ```

use taffy::{
    AlignItems, Dimension, JustifyContent, LengthPercentageAuto, Position, Rect, Size, Style,
};

use crate::geom::CornerSpec;
use crate::icons::IconName;
use crate::unit::scale_by_dpi;
use crate::view::{BORDER_RADIUS_MEDIUM, SMALL_BAR_HEIGHT, THICKNESS_LARGE};

use super::button::Tapped;
use super::{Button, Content, Ctx, Label, LaidOut};

/// The close button was tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

/// A row with a centred title and a close button.
#[derive(crate::view::component::Component)]
#[component(output = Closed)]
pub struct TitleBar {
    #[rect]
    rect: LaidOut,
    #[child]
    label: Label,
    #[child(on = Self::on_close)]
    close: Button,
    #[style]
    style: Style,
}

impl TitleBar {
    /// A bar titled `title` that reports [`Closed`] when the close button is
    /// tapped. The height, border thickness and corner radius of the close
    /// button are those for `dpi`.
    pub fn new(title: impl Into<String>, dpi: u16) -> Self {
        let small = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_LARGE, dpi) as i32;
        let radius = scale_by_dpi(BORDER_RADIUS_MEDIUM, dpi) as i32;
        Self {
            rect: LaidOut::default(),
            label: Label::new(title).with_style(Style {
                margin: Rect {
                    left: LengthPercentageAuto::length(small as f32),
                    right: LengthPercentageAuto::length(small as f32),
                    top: LengthPercentageAuto::length(0.0),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                min_size: Size {
                    width: LengthPercentageAuto::length(0.0),
                    height: LengthPercentageAuto::auto(),
                },
                ..Style::default()
            }),
            close: Button::new(Content::Icon(IconName::Close))
                .with_style(Style {
                    position: Position::Absolute,
                    size: Size {
                        width: Dimension::length((small - thickness) as f32),
                        height: Dimension::length((small - thickness) as f32),
                    },
                    inset: Rect {
                        left: LengthPercentageAuto::auto(),
                        right: LengthPercentageAuto::length(thickness as f32),
                        top: LengthPercentageAuto::length(thickness as f32),
                        bottom: LengthPercentageAuto::auto(),
                    },
                    ..Style::default()
                })
                .with_corners(CornerSpec::Detailed {
                    north_west: 0,
                    north_east: radius - thickness,
                    south_east: 0,
                    south_west: 0,
                }),
            style: Style {
                position: Position::Relative,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: Dimension::auto(),
                    height: Dimension::length(small as f32),
                },
                flex_shrink: 0.0,
                ..Style::default()
            },
        }
    }

    /// Replaces the bar's style, for example to add the margins and padding that
    /// depend on the font. The new style must keep the bar's height and centring
    /// from `new`.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_close(&mut self, _: Tapped, ctx: &mut Ctx<Closed>) {
        ctx.emit(Closed);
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
    use crate::view::component::{AnyComponent, Component, KOBO_SCREENS, dispatch};
    use taffy::FlexDirection;

    const DPI: u16 = 300;

    #[derive(crate::view::component::Component)]
    struct Parent {
        #[rect]
        rect: LaidOut,
        #[child(on = Self::on_bar)]
        bar: TitleBar,
    }

    impl Parent {
        async fn on_bar(&mut self, _: Closed, ctx: &mut Ctx<Closed>) {
            ctx.emit(Closed);
        }
    }

    impl Component for Parent {
        type Output = Closed;

        fn style(&self) -> Style {
            Style {
                flex_direction: FlexDirection::Column,
                ..Style::default()
            }
        }
    }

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

    fn bar_and_children(parent: &Parent) -> (Rectangle, Vec<Rectangle>) {
        (*parent.bar.rect(), child_rects(&parent.bar))
    }

    fn width(rect: &Rectangle) -> i32 {
        rect.max.x - rect.min.x
    }

    fn height(rect: &Rectangle) -> i32 {
        rect.max.y - rect.min.y
    }

    #[tokio::test]
    async fn title_is_centred_in_the_bar_at_every_size() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut parent = Parent {
                rect: LaidOut::default(),
                bar: TitleBar::new("Frontlight", DPI),
            };

            lay_out(&mut parent, screen_width, screen_height).await;

            let (bar, children) = bar_and_children(&parent);
            let label = children[0];
            assert_eq!(width(&bar), screen_width);
            assert!(((label.min.x + label.max.x) - (bar.min.x + bar.max.x)).abs() <= 2);
            assert!(((label.min.y + label.max.y) - (bar.min.y + bar.max.y)).abs() <= 2);
        }
    }

    #[tokio::test]
    async fn long_title_stays_centred_and_clear_of_the_close_button() {
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut parent = Parent {
                rect: LaidOut::default(),
                bar: TitleBar::new("Frontlight settings for this document ".repeat(5), DPI),
            };

            lay_out(&mut parent, screen_width, screen_height).await;

            let (bar, children) = bar_and_children(&parent);
            let (label, close) = (children[0], children[1]);
            assert!(width(&label) > 0);
            assert!(
                bar.contains(&label) && label.max.x <= close.min.x,
                "label {label:?} and close button {close:?} at {screen_width}"
            );
            assert!(((label.min.x + label.max.x) - (bar.min.x + bar.max.x)).abs() <= 2);
        }
    }

    #[tokio::test]
    async fn close_button_sits_inside_the_bar_at_every_size() {
        let small = scale_by_dpi(SMALL_BAR_HEIGHT, DPI) as i32;
        let thickness = scale_by_dpi(THICKNESS_LARGE, DPI) as i32;
        for (screen_width, screen_height) in
            KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)])
        {
            let mut parent = Parent {
                rect: LaidOut::default(),
                bar: TitleBar::new("Frontlight", DPI),
            };

            lay_out(&mut parent, screen_width, screen_height).await;

            let (bar, children) = bar_and_children(&parent);
            let close = children[1];
            assert_eq!(height(&bar), small);
            assert_eq!(width(&close), small - thickness);
            assert_eq!(height(&close), small - thickness);
            assert_eq!(close.max.x, bar.max.x - thickness);
            assert_eq!(close.min.y, bar.min.y + thickness);
            assert_eq!(close.max.y, bar.max.y);
            assert!(close.min.x >= bar.min.x);
        }
    }

    #[tokio::test]
    async fn close_tap_emits_closed() {
        let mut parent = Parent {
            rect: LaidOut::default(),
            bar: TitleBar::new("Frontlight", DPI),
        };

        lay_out(&mut parent, 758, 1024).await;

        let (_, children) = bar_and_children(&parent);
        let close = children[1];
        let centre = Point::new(
            (close.min.x + close.max.x) / 2,
            (close.min.y + close.max.y) / 2,
        );
        let mut ctx = Ctx::<Closed>::new();

        let handled = dispatch(
            &mut parent,
            &Event::Gesture(GestureEvent::Tap(centre)),
            &mut ctx,
        )
        .await;

        assert!(handled);
        assert_eq!(ctx.outputs, vec![Closed]);
    }
}
