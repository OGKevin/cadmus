//! A slider with a minus button on the left and a plus button on the right.
//!
//! The buttons step the slider's value by one. The buttons report `Tapped` and
//! the slider reports `Changed`; the handlers keep those inside the component
//! and only report `Changed` to the owner. A step repaints the slider alone, so
//! the cleanup flash of the slider does not cover the buttons.

use taffy::{Dimension, Size, Style};

use super::{Changed, Slider};
use crate::framebuffer::UpdateMode;
#[cfg(test)]
use crate::geom::Rectangle;
use crate::icons::IconName;
use crate::input::FingerStatus;
use crate::view::component::button::{Button, Content, Tapped};
use crate::view::component::{Ctx, LaidOut};

const BUTTON_WIDTH: f32 = 40.0;

#[derive(crate::view::component::Component)]
#[component(output = Changed)]
pub struct SliderWithButtons {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_decrement)]
    decrement: Button,
    #[child(on = Self::on_slider)]
    slider: Slider,
    #[child(on = Self::on_increment)]
    increment: Button,
    #[style]
    style: Style,
}

impl SliderWithButtons {
    pub fn new(value: f32, min_value: f32, max_value: f32, dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            decrement: Button::new(Content::Icon(IconName::Minus)).with_style(button_style()),
            slider: Slider::new(value, min_value, max_value, dpi),
            increment: Button::new(Content::Icon(IconName::Plus)).with_style(button_style()),
            style: Style::default(),
        }
    }

    /// Sets the taffy style that places this component in its parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Moves the slider to `value`, clamped to its range. The caller relayouts and repaints.
    pub fn set_value(&mut self, value: f32) {
        self.slider.set_value(value);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_decrement(&mut self, _: Tapped, ctx: &mut Ctx<Changed>) {
        self.step(-1.0, ctx);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(changed = ?changed)))]
    async fn on_slider(&mut self, changed: Changed, ctx: &mut Ctx<Changed>) {
        ctx.emit(changed);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_increment(&mut self, _: Tapped, ctx: &mut Ctx<Changed>) {
        self.step(1.0, ctx);
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip(self, ctx))
    )]
    fn step(&mut self, amount: f32, ctx: &mut Ctx<Changed>) {
        self.slider.set_value(self.slider.value() + amount);
        ctx.mark_child_contents_dirty(&self.slider);
        ctx.request_child_paint(&self.slider, UpdateMode::FastMono);
        ctx.emit(Changed {
            value: self.slider.value(),
            status: FingerStatus::Up,
        });
    }
}

fn button_style() -> Style {
    Style {
        size: Size {
            width: Dimension::length(BUTTON_WIDTH),
            height: Dimension::auto(),
        },
        flex_shrink: 0.0,
        ..Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::device::{AppContext, DeviceIdentity};
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use crate::input::DeviceEvent;
    use crate::view::Event;
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, KOBO_SCREENS, Owner, Paint, dispatch};

    fn screen(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn tap(point: Point) -> Event {
        Event::Gesture(GestureEvent::Tap(point))
    }

    fn laid_out(value: f32, context: &mut AppContext) -> SliderWithButtons {
        let mut swb = SliderWithButtons::new(value, 0.0, 100.0, context.device.dpi());
        Layout::new()
            .compute(&mut swb, screen(600, 100), context)
            .expect("layout succeeds");
        swb
    }

    #[tokio::test]
    async fn minus_and_plus_step_the_value_by_one() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let minus = center(swb.decrement.rect());
        let plus = center(swb.increment.rect());

        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut swb, &tap(minus), &mut ctx).await;
        assert_eq!(
            ctx.outputs,
            vec![Changed {
                value: 49.0,
                status: FingerStatus::Up,
            }]
        );

        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut swb, &tap(plus), &mut ctx).await;
        assert_eq!(
            ctx.outputs,
            vec![Changed {
                value: 50.0,
                status: FingerStatus::Up,
            }]
        );
    }

    #[tokio::test]
    async fn stepping_past_either_bound_stops_at_the_bound() {
        let mut context = create_test_context().await;

        let mut top = laid_out(100.0, &mut context);
        let plus = center(top.increment.rect());
        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut top, &tap(plus), &mut ctx).await;
        assert_eq!(
            ctx.outputs,
            vec![Changed {
                value: 100.0,
                status: FingerStatus::Up,
            }]
        );

        let mut bottom = laid_out(0.0, &mut context);
        let minus = center(bottom.decrement.rect());
        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut bottom, &tap(minus), &mut ctx).await;
        assert_eq!(
            ctx.outputs,
            vec![Changed {
                value: 0.0,
                status: FingerStatus::Up,
            }]
        );
    }

    #[tokio::test]
    async fn drag_on_the_slider_reaches_the_adapter_as_changed() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let middle = center(swb.slider.rect());
        let down = Event::Device(DeviceEvent::Finger {
            id: 0,
            time: 0.0,
            status: FingerStatus::Down,
            position: middle,
        });

        let mut ctx = Ctx::<Changed>::new();
        let handled = dispatch(&mut swb, &down, &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs.len(), 1);
        assert!(matches!(
            ctx.outputs[0],
            Changed {
                status: FingerStatus::Down,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn buttons_sit_at_the_edges_and_the_slider_fills_the_middle_at_every_resolution() {
        let mut context = create_test_context().await;
        let dpi = context.device.dpi();
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let bounds = screen(width, height);
            let mut swb = SliderWithButtons::new(50.0, 0.0, 100.0, dpi);
            Layout::new()
                .compute(&mut swb, bounds, &mut context)
                .expect("layout succeeds");

            let decrement = *swb.decrement.rect();
            let slider = *swb.slider.rect();
            let increment = *swb.increment.rect();
            let label = format!("{width}x{height}");

            assert_eq!(*swb.rect(), bounds, "component at {label}");
            assert_eq!(decrement.min.x, 0, "minus at the left edge at {label}");
            assert_eq!(
                decrement.width() as f32,
                BUTTON_WIDTH,
                "minus width at {label}"
            );
            assert_eq!(increment.max.x, width, "plus at the right edge at {label}");
            assert_eq!(
                increment.width() as f32,
                BUTTON_WIDTH,
                "plus width at {label}"
            );
            assert_eq!(
                slider.min.x, decrement.max.x,
                "slider starts after minus at {label}"
            );
            assert_eq!(
                slider.max.x, increment.min.x,
                "slider ends before plus at {label}"
            );
            for part in [decrement, slider, increment] {
                assert_eq!(part.min.y, 0, "part starts at the top at {label}");
                assert_eq!(
                    part.height() as i32,
                    height,
                    "part fills the height at {label}"
                );
            }
        }
    }

    fn finger(status: FingerStatus, position: Point) -> Event {
        Event::Device(DeviceEvent::Finger {
            id: 0,
            time: 0.0,
            status,
            position,
        })
    }

    #[tokio::test]
    async fn stepping_repaints_and_flashes_only_the_slider() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let slider = *swb.slider.rect();
        let minus = center(swb.decrement.rect());

        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut swb, &tap(minus), &mut ctx).await;

        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect: slider,
                mode: UpdateMode::FastMono,
                wait: false,
            }]
        );
        assert_eq!(ctx.pass.flashes, vec![slider]);
        assert!(!ctx.pass.layout_dirty);
        assert_eq!(ctx.pass.dirty_contents, vec![Owner::of(&swb.slider).key]);
    }

    #[tokio::test]
    async fn button_presses_schedule_no_flash() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let minus_rect = *swb.decrement.rect();
        let minus = center(&minus_rect);

        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut swb, &finger(FingerStatus::Down, minus), &mut ctx).await;
        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect: minus_rect,
                mode: UpdateMode::FastMono,
                wait: true,
            }]
        );
        assert!(ctx.pass.flashes.is_empty());

        let mut ctx = Ctx::<Changed>::new();
        dispatch(&mut swb, &finger(FingerStatus::Up, minus), &mut ctx).await;
        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect: minus_rect,
                mode: UpdateMode::Gui,
                wait: true,
            }]
        );
        assert!(ctx.pass.flashes.is_empty());
    }
}
