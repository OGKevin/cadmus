//! A slider with a minus button on the left and a plus button on the right.
//!
//! The buttons step the slider's value by one. The adapter only sees `Changed`:
//! the buttons' and the slider's own messages stay inside the component.

use taffy::{Dimension, Size, Style};

use super::{Changed, Slider};
use crate::framebuffer::UpdateMode;
#[cfg(test)]
use crate::geom::Rectangle;
use crate::icons::IconName;
use crate::input::FingerStatus;
use crate::view::component::button::{Button, Content};
use crate::view::component::{Component, Ctx, LaidOut};

const BUTTON_WIDTH: f32 = 40.0;

/// Messages within the component and the one message the adapter receives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Message {
    /// From the slider, re-emitted as `Changed`.
    Slider(Changed),
    /// From a button, steps the value by this amount.
    Step(f32),
    /// Emitted to the adapter. Never delivered back to this component.
    Changed(Changed),
}

#[derive(crate::view::component::Component)]
#[component(interactive)]
pub struct SliderWithButtons {
    #[rect]
    rect: LaidOut,
    #[child]
    decrement: Button<Message>,
    #[child(map = Message::Slider)]
    slider: Slider,
    #[child]
    increment: Button<Message>,
    style: Style,
}

impl SliderWithButtons {
    pub fn new(value: f32, min_value: f32, max_value: f32, dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            decrement: Button::new(Content::Icon(IconName::Minus), Message::Step(-1.0))
                .with_style(button_style()),
            slider: Slider::new(value, min_value, max_value, dpi),
            increment: Button::new(Content::Icon(IconName::Plus), Message::Step(1.0))
                .with_style(button_style()),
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

impl Component for SliderWithButtons {
    type Message = Message;

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip(self, ctx))
    )]
    fn update(&mut self, msg: Message, ctx: &mut Ctx<Message>) {
        match msg {
            Message::Slider(changed) => ctx.emit(Message::Changed(changed)),
            Message::Step(amount) => {
                self.slider.set_value(self.slider.value() + amount);
                ctx.mark_layout_dirty();
                ctx.request_paint(UpdateMode::Gui);
                ctx.emit(Message::Changed(Changed {
                    value: self.slider.value(),
                    status: FingerStatus::Up,
                }));
            }
            Message::Changed(_) => {}
        }
    }

    fn style(&self) -> Style {
        self.style.clone()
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
    use crate::view::component::{Children, KOBO_SCREENS, Paint, dispatch};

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

        let mut ctx = Ctx::new();
        dispatch(&mut swb, &tap(minus), &mut ctx).await;
        assert_eq!(
            ctx.messages,
            vec![Message::Changed(Changed {
                value: 49.0,
                status: FingerStatus::Up,
            })]
        );

        let mut ctx = Ctx::new();
        dispatch(&mut swb, &tap(plus), &mut ctx).await;
        assert_eq!(
            ctx.messages,
            vec![Message::Changed(Changed {
                value: 50.0,
                status: FingerStatus::Up,
            })]
        );
    }

    #[tokio::test]
    async fn stepping_past_either_bound_stops_at_the_bound() {
        let mut context = create_test_context().await;

        let mut top = laid_out(100.0, &mut context);
        let plus = center(top.increment.rect());
        let mut ctx = Ctx::new();
        dispatch(&mut top, &tap(plus), &mut ctx).await;
        assert_eq!(
            ctx.messages,
            vec![Message::Changed(Changed {
                value: 100.0,
                status: FingerStatus::Up,
            })]
        );

        let mut bottom = laid_out(0.0, &mut context);
        let minus = center(bottom.decrement.rect());
        let mut ctx = Ctx::new();
        dispatch(&mut bottom, &tap(minus), &mut ctx).await;
        assert_eq!(
            ctx.messages,
            vec![Message::Changed(Changed {
                value: 0.0,
                status: FingerStatus::Up,
            })]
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

        let mut ctx = Ctx::new();
        let handled = dispatch(&mut swb, &down, &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.messages.len(), 1);
        assert!(matches!(
            ctx.messages[0],
            Message::Changed(Changed {
                status: FingerStatus::Down,
                ..
            })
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
    async fn stepping_queues_a_non_waiting_repaint_of_the_component() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let rect = *swb.rect();
        let minus = center(swb.decrement.rect());

        let mut ctx = Ctx::new();
        dispatch(&mut swb, &tap(minus), &mut ctx).await;

        assert!(ctx.pass.paints.contains(&Paint {
            rect,
            mode: UpdateMode::FastMono,
            wait: false,
        }));
    }

    #[tokio::test]
    async fn button_presses_queue_non_waiting_paints() {
        let mut context = create_test_context().await;
        let mut swb = laid_out(50.0, &mut context);
        let minus_rect = *swb.decrement.rect();
        let minus = center(&minus_rect);

        let mut ctx = Ctx::new();
        dispatch(&mut swb, &finger(FingerStatus::Down, minus), &mut ctx).await;
        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect: minus_rect,
                mode: UpdateMode::FastMono,
                wait: false,
            }]
        );

        let mut ctx = Ctx::new();
        dispatch(&mut swb, &finger(FingerStatus::Up, minus), &mut ctx).await;
        assert!(ctx.pass.paints.iter().all(|paint| !paint.wait));
        assert!(ctx.pass.paints.contains(&Paint {
            rect: minus_rect,
            mode: UpdateMode::FastMono,
            wait: false,
        }));
    }
}
