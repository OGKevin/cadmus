//! The top bar of the Pull request list: Back, the centred title and Refresh.

use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Rect, Size, Style,
};

use crate::color::{BLACK, WHITE};
use crate::device::AppContext;
use crate::fl;
use crate::unit::scale_by_dpi;
use crate::view::component::{
    Button, Component, Content, Ctx, Label, LaidOut, Node, Stack, Tapped, node,
};
use crate::view::{BIG_BAR_HEIGHT, SMALL_BAR_HEIGHT, THICKNESS_SMALL};

/// What the bar reports to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarOutput {
    Back,
    Refresh,
}

/// A row with Back on the left, the title in the centre and Refresh on the
/// right.
#[derive(crate::view::component::Component)]
pub(super) struct Bar {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_back)]
    pub(super) back: Button,
    #[child]
    pub(super) title: Label,
    #[child(on = Self::on_refresh)]
    pub(super) refresh: Option<Button>,
    small: i32,
    side_min: i32,
    line_thickness: i32,
    edge: i32,
}

impl Bar {
    /// Builds the bar at `dpi`. Refresh is shown only when `show_refresh`.
    pub(super) fn new(dpi: u16, show_refresh: bool) -> Self {
        let small = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let edge = scale_by_dpi(24.0, dpi) as i32;
        let padding = scale_by_dpi(32.0, dpi);
        let button_height = (small - scale_by_dpi(32.0, dpi) as i32) as f32;
        let button_style = Style {
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(button_height),
            },
            flex_shrink: 0.0,
            padding: Rect {
                left: LengthPercentage::length(padding),
                right: LengthPercentage::length(padding),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..Style::default()
        };
        let title_style = Style {
            flex_shrink: 1.0,
            min_size: Size {
                width: LengthPercentageAuto::length(0.0),
                height: LengthPercentageAuto::auto(),
            },
            ..Style::default()
        };
        let refresh = show_refresh
            .then(|| Button::new(Content::Text(fl!("refresh"))).with_style(button_style.clone()));
        Self {
            rect: LaidOut::default(),
            back: Button::new(Content::Text(fl!("back"))).with_style(button_style),
            title: Label::new(fl!("ota-pull-requests-title")).with_style(title_style),
            refresh,
            small,
            side_min: scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32,
            line_thickness: scale_by_dpi(THICKNESS_SMALL, dpi) as i32,
            edge,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_back(&mut self, _: Tapped, ctx: &mut Ctx<BarOutput>) {
        ctx.emit(BarOutput::Back);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_refresh(&mut self, _: Tapped, ctx: &mut Ctx<BarOutput>) {
        ctx.emit(BarOutput::Refresh);
    }
}

impl Component for Bar {
    type Output = BarOutput;

    fn layout(&self) -> Node<'_> {
        let side_style = Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            flex_shrink: 0.0,
            min_size: Size {
                width: LengthPercentageAuto::length(self.side_min as f32),
                height: LengthPercentageAuto::auto(),
            },
            size: Size {
                width: Dimension::auto(),
                height: Dimension::percent(1.0),
            },
            ..Style::default()
        };
        let mut left_style = side_style.clone();
        left_style.padding.left = LengthPercentage::length(self.edge as f32);
        let mut right_style = side_style;
        right_style.padding.right = LengthPercentage::length(self.edge as f32);
        let left = Stack::row([node(&self.back)])
            .with_style(left_style)
            .justify_content(JustifyContent::FLEX_START);
        let right_children: Vec<Node<'_>> = self
            .refresh
            .as_ref()
            .map(|refresh| node(refresh))
            .into_iter()
            .collect();
        let right = Stack::row(right_children)
            .with_style(right_style)
            .justify_content(JustifyContent::FLEX_END);
        Node::group([left.into(), node(&self.title), right.into()])
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    fn render(&self, context: &mut AppContext) {
        let (fb, _) = context.framebuffer_with_dpi();
        fb.draw_rectangle(&self.rect, WHITE);
        let top = self.rect.max.y - self.line_thickness;
        let line = rect![self.rect.min.x, top, self.rect.max.x, self.rect.max.y];
        fb.draw_rectangle(&line, BLACK);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::length(self.small as f32),
            },
            flex_shrink: 0.0,
            ..Style::default()
        }
    }
}
