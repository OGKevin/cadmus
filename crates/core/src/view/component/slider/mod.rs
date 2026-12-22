//! A horizontal slider with a draggable knob and a value readout.
//!
//! The track, the fill, the knob and the readout are child components. Taffy
//! places every one of them: the track and the travel box are centred by the
//! slider's `align_items`, the knob and the fill are positioned by percent
//! insets of the travel box, and the readout sits above the knob and beside it
//! with a margin. Rendering only draws into each component's own rectangle.
//!
//! While a finger is down on the slider it keeps the pointer, so dragging past
//! the edge still moves the value to the end of the track. Other fingers do not
//! move it.

use std::convert::Infallible;

use taffy::{AlignItems, Dimension, LengthPercentageAuto, Position, Rect, Size, Style};

use crate::color::{BLACK, Color, PROGRESS_EMPTY, PROGRESS_FULL, PROGRESS_VALUE, WHITE};
use crate::device::AppContext;
use crate::font::SLIDER_VALUE;
use crate::framebuffer::UpdateMode;
#[cfg(test)]
use crate::geom::Rectangle;
use crate::geom::{BorderSpec, CornerSpec, halves};
use crate::input::{DeviceEvent, FingerStatus};
use crate::unit::scale_by_dpi;
use crate::view::{Event, THICKNESS_SMALL};

use super::{Component, Ctx, Label, LaidOut};

mod with_buttons;

pub use with_buttons::SliderWithButtons;

const PROGRESS_HEIGHT: f32 = 7.0;
const BUTTON_DIAMETER: f32 = 46.0;

const AUTO: LengthPercentageAuto = LengthPercentageAuto::auto();
const ZERO: LengthPercentageAuto = LengthPercentageAuto::length(0.0);

/// The value after a finger event on the slider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Changed {
    pub value: f32,
    pub status: FingerStatus,
}

/// Pixel sizes of the slider parts for one DPI.
#[derive(Clone, Copy)]
struct Metrics {
    diameter: i32,
    progress_height: i32,
    border: i32,
}

impl Metrics {
    fn new(dpi: u16) -> Self {
        Self {
            diameter: scale_by_dpi(BUTTON_DIAMETER, dpi) as i32,
            progress_height: scale_by_dpi(PROGRESS_HEIGHT, dpi) as i32,
            border: scale_by_dpi(THICKNESS_SMALL, dpi) as i32,
        }
    }
}

/// A rounded rectangle, optionally bordered. It has no children and emits nothing.
#[derive(crate::view::component::Component)]
struct Shape {
    #[rect]
    rect: LaidOut,
    style: Style,
    corners: CornerSpec,
    fill: Color,
    border: Option<BorderSpec>,
}

impl Shape {
    fn new(fill: Color, corners: CornerSpec, border: Option<BorderSpec>) -> Self {
        Self {
            rect: LaidOut::default(),
            style: Style::default(),
            corners,
            fill,
            border,
        }
    }

    fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    fn set_fill(&mut self, fill: Color) {
        self.fill = fill;
    }
}

impl Component for Shape {
    type Output = Infallible;

    fn render(&self, context: &mut AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        match &self.border {
            Some(border) => {
                fb.draw_rounded_rectangle_with_border(&self.rect, &self.corners, border, &self.fill)
            }
            None => fb.draw_rounded_rectangle(&self.rect, &self.corners, self.fill),
        }
    }

    fn style(&self) -> Style {
        self.style.clone()
    }
}

/// The knob's span of travel: a box as wide as the slider minus the knob's
/// diameter. The knob's left inset is a percentage of this width, so the knob
/// moves from the start to the end of the travel exactly.
#[derive(crate::view::component::Component)]
#[component(output = Infallible)]
struct Travel {
    #[rect]
    rect: LaidOut,
    #[style]
    style: Style,
    #[child]
    fill: Shape,
    #[child]
    knob: Shape,
    #[child]
    value: Label,
}

impl Travel {
    fn set_style(&mut self, style: Style) {
        self.style = style;
    }
}

#[derive(crate::view::component::Component)]
#[component(interactive)]
pub struct Slider {
    #[rect]
    rect: LaidOut,
    #[child]
    track: Shape,
    #[child]
    travel: Travel,
    dpi: u16,
    value: f32,
    min_value: f32,
    max_value: f32,
    /// The finger that holds the knob.
    finger: Option<i32>,
    last_x: i32,
}

impl Slider {
    /// `dpi` scales the knob and the track. The component's event handler has no
    /// device context, so the geometry needs the value up front.
    pub fn new(value: f32, min_value: f32, max_value: f32, dpi: u16) -> Self {
        let metrics = Metrics::new(dpi);
        let (small_radius, _) = halves(metrics.diameter);
        let (small_mini, _) = halves(metrics.progress_height);
        let (small_fill, _) = halves(metrics.progress_height - 2 * metrics.border);
        let mut slider = Self {
            rect: LaidOut::default(),
            track: Shape::new(
                PROGRESS_EMPTY,
                CornerSpec::Uniform(small_mini),
                Some(BorderSpec {
                    thickness: metrics.border as u16,
                    color: BLACK,
                }),
            ),
            travel: Travel {
                rect: LaidOut::default(),
                style: Style::default(),
                fill: Shape::new(PROGRESS_FULL, CornerSpec::Uniform(small_fill), None),
                knob: Shape::new(
                    WHITE,
                    CornerSpec::Uniform(small_radius),
                    Some(BorderSpec {
                        thickness: (2 * metrics.border) as u16,
                        color: BLACK,
                    }),
                ),
                value: Label::new("")
                    .with_font(SLIDER_VALUE)
                    .with_color(PROGRESS_VALUE),
            },
            dpi,
            value,
            min_value,
            max_value,
            finger: None,
            last_x: -1,
        };
        slider.sync();
        slider
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Sets the value, clamped to the bounds. Does not emit an output.
    pub fn set_value(&mut self, value: f32) {
        self.value = value.clamp(self.min_value, self.max_value);
        self.sync();
    }

    fn progress(&self) -> f32 {
        ((self.value - self.min_value) / (self.max_value - self.min_value)).clamp(0.0, 1.0)
    }

    /// Writes the taffy styles and the readout text from the value.
    fn sync(&mut self) {
        let metrics = Metrics::new(self.dpi);
        let (small_radius, big_radius) = halves(metrics.diameter);
        let (small_mini, big_mini) = halves(metrics.progress_height);
        let progress = self.progress();
        let diameter = metrics.diameter as f32;

        self.track.set_style(Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::length((small_radius - big_mini) as f32),
                right: LengthPercentageAuto::length((big_radius - small_mini) as f32),
                top: AUTO,
                bottom: AUTO,
            },
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(metrics.progress_height as f32),
            },
            ..Style::default()
        });

        self.travel.set_style(Style {
            position: Position::Absolute,
            inset: Rect {
                left: ZERO,
                right: LengthPercentageAuto::length(diameter),
                top: AUTO,
                bottom: AUTO,
            },
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(diameter),
            },
            align_items: AlignItems::CENTER,
            ..Style::default()
        });

        self.travel.fill.set_style(Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::length(
                    (small_radius - big_mini + metrics.border) as f32,
                ),
                right: LengthPercentageAuto::percent(1.0 - progress),
                top: AUTO,
                bottom: AUTO,
            },
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length((metrics.progress_height - 2 * metrics.border) as f32),
            },
            ..Style::default()
        });

        self.travel.knob.set_style(Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::percent(progress),
                right: AUTO,
                top: AUTO,
                bottom: AUTO,
            },
            size: Size {
                width: Dimension::length(diameter),
                height: Dimension::length(diameter),
            },
            ..Style::default()
        });
        self.travel
            .knob
            .set_fill(if self.finger.is_some() { BLACK } else { WHITE });

        let (inset, margin) = if self.value > (self.min_value + self.max_value) / 2.0 {
            (
                Rect {
                    left: AUTO,
                    right: LengthPercentageAuto::percent(1.0 - progress),
                    top: AUTO,
                    bottom: LengthPercentageAuto::percent(1.0),
                },
                Rect {
                    left: ZERO,
                    right: ZERO,
                    top: ZERO,
                    bottom: ZERO,
                },
            )
        } else {
            (
                Rect {
                    left: LengthPercentageAuto::percent(progress),
                    right: AUTO,
                    top: AUTO,
                    bottom: LengthPercentageAuto::percent(1.0),
                },
                Rect {
                    left: LengthPercentageAuto::length(diameter),
                    right: ZERO,
                    top: ZERO,
                    bottom: ZERO,
                },
            )
        };
        self.travel.value.set_style(Style {
            position: Position::Absolute,
            inset,
            margin,
            ..Style::default()
        });
        self.travel.value.set_text(format!("{:.1}", self.value));
    }

    /// Moves the value to the knob position under `x_hit`.
    fn update_value(&mut self, x_hit: i32) {
        let button_diameter = Metrics::new(self.dpi).diameter;
        let (small_radius, big_radius) = halves(button_diameter);
        let x_offset = x_hit
            .max(self.rect.min.x + small_radius)
            .min(self.rect.max.x - big_radius);
        let progress = ((x_offset - self.rect.min.x - small_radius) as f32
            / (self.rect.width() as i32 - button_diameter) as f32)
            .clamp(0.0, 1.0);
        self.value = self.min_value + progress * (self.max_value - self.min_value);
    }

    fn drag_to(&mut self, x: i32, status: FingerStatus, ctx: &mut Ctx<Changed>) {
        self.update_value(x);
        self.sync();
        self.last_x = x;
        ctx.mark_contents_dirty();
        ctx.request_paint(UpdateMode::FastMono);
        ctx.emit(Changed {
            value: self.value,
            status,
        });
    }
}

impl Component for Slider {
    type Output = Changed;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(event = ?evt, value = self.value), ret))]
    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<Changed>) -> bool {
        let Event::Device(DeviceEvent::Finger {
            id,
            status,
            position,
            ..
        }) = evt
        else {
            return false;
        };
        let held = self.finger == Some(*id);
        let status = *status;
        match status {
            FingerStatus::Down => {
                self.finger = Some(*id);
                self.drag_to(position.x, status, ctx);
                true
            }
            FingerStatus::Motion if held && position.x != self.last_x => {
                self.drag_to(position.x, status, ctx);
                true
            }
            FingerStatus::Up if held => {
                self.finger = None;
                if position.x != self.last_x {
                    self.update_value(position.x);
                    self.last_x = position.x;
                }
                self.sync();
                ctx.mark_contents_dirty();
                ctx.request_paint(UpdateMode::FastMono);
                ctx.emit(Changed {
                    value: self.value,
                    status,
                });
                true
            }
            _ => held,
        }
    }

    fn captures_pointer(&self) -> bool {
        self.finger.is_some()
    }

    fn render(&self, context: &mut AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, WHITE);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        Style {
            position: Position::Relative,
            flex_grow: 1.0,
            align_items: AlignItems::CENTER,
            ..Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::Point;
    use crate::view::component::Children;
    use crate::view::component::Owner;
    use crate::view::component::layout::Layout;
    use crate::view::component::{KOBO_SCREENS, Paint, Pass, dispatch};

    const DPI: u16 = 300;

    fn track() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(600, 100))
    }

    fn paint(mode: UpdateMode, wait: bool) -> Paint {
        Paint {
            rect: track(),
            mode,
            wait,
        }
    }

    fn placed_slider() -> Slider {
        let mut slider = Slider::new(0.0, 0.0, 100.0, DPI);
        slider.rect = LaidOut::at(track());
        slider
    }

    fn finger(status: FingerStatus, x: i32) -> Event {
        finger_with_id(0, status, x)
    }

    fn finger_with_id(id: i32, status: FingerStatus, x: i32) -> Event {
        Event::Device(DeviceEvent::Finger {
            id,
            time: 0.0,
            status,
            position: Point::new(x, 50),
        })
    }

    async fn send(slider: &mut Slider, evt: Event) -> Ctx<Changed> {
        let mut ctx = Ctx::new();
        dispatch(slider, &evt, &mut ctx).await;
        ctx
    }

    fn bounds(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn near(actual: i32, expected: i32) -> bool {
        (actual - expected).abs() <= 1
    }

    fn sizes() -> Vec<(i32, i32)> {
        KOBO_SCREENS
            .into_iter()
            .flat_map(|(w, h)| [(w, h), (h, w)])
            .collect()
    }

    #[tokio::test]
    async fn drag_moves_the_value_and_requests_a_redraw() {
        let mut slider = placed_slider();

        let ctx = send(&mut slider, finger(FingerStatus::Down, 100)).await;
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::FastMono, false)]);
        let pressed = ctx.outputs[0];
        assert_eq!(pressed.status, FingerStatus::Down);

        let ctx = send(&mut slider, finger(FingerStatus::Motion, 500)).await;
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::FastMono, false)]);
        let dragged = ctx.outputs[0];
        assert_eq!(dragged.status, FingerStatus::Motion);
        assert!(dragged.value > pressed.value);

        let ctx = send(&mut slider, finger(FingerStatus::Up, 500)).await;
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::FastMono, false)]);
        assert_eq!(
            ctx.outputs,
            vec![Changed {
                value: dragged.value,
                status: FingerStatus::Up,
            }]
        );
        assert_eq!(slider.value(), dragged.value);
        assert!(!slider.captures_pointer());
    }

    #[tokio::test]
    async fn a_drag_lays_out_only_the_slider() {
        let mut slider = placed_slider();
        for (status, x) in [
            (FingerStatus::Down, 100),
            (FingerStatus::Motion, 500),
            (FingerStatus::Up, 400),
        ] {
            let ctx = send(&mut slider, finger(status, x)).await;
            assert!(!ctx.pass.layout_dirty, "{status:?}");
            assert_eq!(
                ctx.pass.dirty_contents,
                vec![Owner::of(&slider).key],
                "{status:?}"
            );
        }
    }

    #[tokio::test]
    async fn captured_drag_past_the_edge_clamps_to_the_end() {
        let mut slider = placed_slider();
        send(&mut slider, finger(FingerStatus::Down, 100)).await;
        assert!(slider.captures_pointer());

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        let handled = dispatch(&mut slider, &finger(FingerStatus::Motion, 5000), &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs.last().map(|c| c.value), Some(100.0));
        assert_eq!(slider.value(), 100.0);
    }

    #[tokio::test]
    async fn another_finger_does_not_move_or_release_the_knob() {
        let mut slider = placed_slider();
        send(&mut slider, finger(FingerStatus::Down, 100)).await;
        let held = slider.value();

        for status in [FingerStatus::Motion, FingerStatus::Up] {
            let mut ctx = Ctx::with_pass(Pass {
                captured: true,
                ..Pass::default()
            });
            assert!(!dispatch(&mut slider, &finger_with_id(1, status, 500), &mut ctx).await);
            assert!(ctx.outputs.is_empty());
            assert_eq!(slider.value(), held);
            assert!(slider.captures_pointer());
        }

        send(&mut slider, finger(FingerStatus::Up, 100)).await;
        assert!(!slider.captures_pointer());
    }

    #[test]
    fn set_value_clamps_to_the_range() {
        let mut slider = Slider::new(50.0, 0.0, 100.0, DPI);

        slider.set_value(150.0);
        assert_eq!(slider.value(), 100.0);

        slider.set_value(-5.0);
        assert_eq!(slider.value(), 0.0);
    }

    #[tokio::test]
    async fn slider_fills_the_rectangle_it_is_laid_out_in_at_every_resolution() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        for (width, height) in sizes() {
            let mut slider = Slider::new(50.0, 0.0, 100.0, DPI);
            layout
                .compute(&mut slider, bounds(width, height), &mut context)
                .expect("layout succeeds");

            let placed = *slider.rect();
            assert_eq!(
                (
                    placed.min.x,
                    placed.min.y,
                    placed.width() as i32,
                    placed.height() as i32
                ),
                (0, 0, width, height),
                "slider at {width}x{height}"
            );
        }
    }

    #[tokio::test]
    async fn the_knob_travels_the_width_between_the_track_ends() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let metrics = Metrics::new(DPI);
        for (width, height) in sizes() {
            for value in [0.0, 25.0, 50.0, 100.0] {
                let mut slider = Slider::new(value, 0.0, 100.0, DPI);
                layout
                    .compute(&mut slider, bounds(width, height), &mut context)
                    .expect("layout succeeds");

                let knob = *slider.travel.knob.rect();
                let expected = ((value / 100.0) * (width - metrics.diameter) as f32).round() as i32;
                assert!(
                    near(knob.min.x, expected),
                    "knob at {width}x{height} value {value}: left {} expected {expected}",
                    knob.min.x
                );
                assert!(near(knob.width() as i32, metrics.diameter));
                assert!(near(knob.height() as i32, metrics.diameter));
            }
        }
    }

    #[tokio::test]
    async fn the_fill_runs_from_the_track_start_to_the_knob() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let metrics = Metrics::new(DPI);
        for (width, height) in sizes() {
            for value in [25.0, 50.0, 75.0] {
                let mut slider = Slider::new(value, 0.0, 100.0, DPI);
                layout
                    .compute(&mut slider, bounds(width, height), &mut context)
                    .expect("layout succeeds");

                let track = *slider.track.rect();
                let fill = *slider.travel.fill.rect();
                let knob = *slider.travel.knob.rect();
                assert!(
                    near(fill.min.x, track.min.x + metrics.border),
                    "fill start at {width}x{height} value {value}"
                );
                assert!(
                    near(fill.max.x, knob.min.x),
                    "fill end at {width}x{height} value {value}: {} vs knob {}",
                    fill.max.x,
                    knob.min.x
                );
                assert!(near(track.height() as i32, metrics.progress_height));
            }
        }
    }

    #[tokio::test]
    async fn the_readout_sits_above_the_knob_on_the_side_away_from_the_middle() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        for (width, height) in sizes() {
            for (value, right_of_knob) in [(25.0, true), (75.0, false)] {
                let mut slider = Slider::new(value, 0.0, 100.0, DPI);
                layout
                    .compute(&mut slider, bounds(width, height), &mut context)
                    .expect("layout succeeds");
                let track = *slider.track.rect();
                let knob = *slider.travel.knob.rect();
                let label = *slider.travel.value.rect();
                assert!(
                    near(label.max.y, knob.min.y),
                    "readout baseline at knob top at {width}x{height} value {value}: \
                     label bottom {} knob top {}",
                    label.max.y,
                    knob.min.y
                );
                assert!(
                    label.max.y <= track.min.y || label.min.y >= track.max.y,
                    "readout overlaps track at {width}x{height} value {value}: \
                     label {}..{} track {}..{}",
                    label.min.y,
                    label.max.y,
                    track.min.y,
                    track.max.y
                );
                if right_of_knob {
                    assert!(
                        near(label.min.x, knob.max.x),
                        "readout right of the knob at {width}x{height} value {value}"
                    );
                } else {
                    assert!(
                        near(label.max.x, knob.min.x),
                        "readout left of the knob at {width}x{height} value {value}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn moving_the_value_and_relaying_out_moves_the_knob() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let (width, height) = sizes()[0];
        let mut slider = Slider::new(0.0, 0.0, 100.0, DPI);
        layout
            .compute(&mut slider, bounds(width, height), &mut context)
            .expect("layout succeeds");
        assert!(near(slider.travel.knob.rect().min.x, 0));

        slider.set_value(100.0);
        layout
            .compute(&mut slider, bounds(width, height), &mut context)
            .expect("layout succeeds");
        assert!(near(slider.travel.knob.rect().max.x, width));
    }
}
