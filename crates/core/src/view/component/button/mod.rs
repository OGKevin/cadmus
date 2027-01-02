//! A tappable box that shows a text label or an icon.
//!
//! A tap emits [`Tapped`]. While a finger is down on the button it is drawn
//! inverted, and it keeps the pointer until that finger lifts, so a release
//! outside the box still ends the press and another finger does not. The press
//! uses `UpdateMode::FastMono` and the release `UpdateMode::Gui`, which also
//! restores the grey levels. No cleanup flash follows.
//!
//! The content is a child component, centred in the button by the button's own
//! style. The button draws only its background and border, inside its rectangle.

use taffy::{AlignItems, JustifyContent, Style};

use crate::color::{Color, TEXT_INVERTED_HARD, TEXT_NORMAL};
use crate::device::{AppContext, DeviceIdentity};
use crate::framebuffer::UpdateMode;
use crate::geom::{BorderSpec, CornerSpec};
use crate::gesture::GestureEvent;
use crate::icons::IconName;
use crate::input::{DeviceEvent, FingerStatus};
use crate::unit::scale_by_dpi;
use crate::view::{BORDER_RADIUS_LARGE, Event, THICKNESS_MEDIUM};

use super::{Component, Ctx, Icon, Label, LaidOut};

/// What the button shows.
pub enum Content {
    /// A label in the normal font, inside a rounded border.
    Text(String),
    /// A named icon from the `icons` directory, on a filled background.
    Icon(IconName),
}

/// The button was tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tapped;

#[derive(crate::view::component::Component)]
pub struct Button {
    #[rect]
    rect: LaidOut,
    #[child]
    label: Option<Label>,
    #[child]
    icon: Option<Icon>,
    style: Style,
    corners: Option<CornerSpec>,
    /// The finger that holds the button down.
    finger: Option<i32>,
    disabled: bool,
}

impl Button {
    /// A button that shows `content` and emits [`Tapped`] when tapped.
    pub fn new(content: Content) -> Self {
        let (label, icon) = match content {
            Content::Text(text) => (Some(Label::new(text)), None),
            Content::Icon(name) => (None, Some(Icon::new(name))),
        };
        let mut button = Self {
            rect: LaidOut::default(),
            label,
            icon,
            style: Style::default(),
            corners: None,
            finger: None,
            disabled: false,
        };
        button.sync_colors();
        button
    }

    /// The taffy style that places the button in its parent. The content is
    /// always centred in the button.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// A disabled button is drawn greyed out and does not emit [`Tapped`].
    pub fn disabled(mut self, value: bool) -> Self {
        self.set_disabled(value);
        self
    }

    /// Enables or disables the button. The caller repaints.
    pub fn set_disabled(&mut self, value: bool) {
        self.disabled = value;
        self.sync_colors();
    }

    /// The shape of the background and of the border. Without it a text button
    /// has rounded corners and an icon button has square ones.
    pub fn with_corners(mut self, corners: CornerSpec) -> Self {
        self.corners = Some(corners);
        self
    }

    fn scheme(&self) -> [Color; 3] {
        if self.finger.is_some() {
            TEXT_INVERTED_HARD
        } else {
            TEXT_NORMAL
        }
    }

    fn foreground(&self) -> Color {
        let scheme = self.scheme();
        if self.disabled { scheme[2] } else { scheme[1] }
    }

    fn sync_colors(&mut self) {
        let foreground = self.foreground();
        if let Some(label) = self.label.as_mut() {
            label.set_color(foreground);
        }
        if let Some(icon) = self.icon.as_mut() {
            icon.set_color(foreground);
        }
    }
}

impl Component for Button {
    type Output = Tapped;

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(event = ?evt, disabled = self.disabled), ret))]
    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<Tapped>) -> bool {
        match evt {
            Event::Device(DeviceEvent::Finger { id, status, .. }) => match status {
                FingerStatus::Down if !self.disabled => {
                    self.finger = Some(*id);
                    self.sync_colors();
                    ctx.request_paint(UpdateMode::FastMono);
                    true
                }
                FingerStatus::Up if self.finger == Some(*id) => {
                    self.finger = None;
                    self.sync_colors();
                    ctx.request_paint(UpdateMode::Gui);
                    true
                }
                _ => false,
            },
            Event::Gesture(GestureEvent::Tap(_)) => {
                if !self.disabled {
                    ctx.emit(Tapped);
                }
                true
            }
            _ => false,
        }
    }

    fn captures_pointer(&self) -> bool {
        self.finger.is_some()
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect, finger = ?self.finger)))]
    fn render(&self, context: &mut AppContext) {
        let scheme = self.scheme();
        let foreground = self.foreground();
        let dpi = context.device.dpi();
        let (fb, _, _) = context.framebuffer_and_fonts();

        if self.icon.is_some() {
            match self.corners {
                Some(corners) => fb.draw_rounded_rectangle(&self.rect, &corners, scheme[0]),
                None => fb.draw_rectangle(&self.rect, scheme[0]),
            }
        } else {
            let corners = self.corners.unwrap_or_else(|| {
                CornerSpec::Uniform(scale_by_dpi(BORDER_RADIUS_LARGE, dpi) as i32)
            });
            let border = BorderSpec {
                thickness: scale_by_dpi(THICKNESS_MEDIUM, dpi) as u16,
                color: foreground,
            };
            fb.draw_rounded_rectangle_with_border(&self.rect, &corners, &border, &scheme[0]);
        }
    }

    fn style(&self) -> Style {
        let mut style = self.style.clone();
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, KOBO_SCREENS, Paint, Pass, dispatch};

    fn rect(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn placed_button() -> Button {
        let mut button = Button::new(Content::Text("Save".to_owned()));
        button.rect = LaidOut::at(rect(100, 50));
        button
    }

    fn paint(mode: UpdateMode, wait: bool) -> Paint {
        Paint {
            rect: rect(100, 50),
            mode,
            wait,
        }
    }

    fn finger(status: FingerStatus, x: i32, y: i32) -> Event {
        finger_with_id(0, status, x, y)
    }

    fn finger_with_id(id: i32, status: FingerStatus, x: i32, y: i32) -> Event {
        Event::Device(DeviceEvent::Finger {
            id,
            time: 0.0,
            status,
            position: Point::new(x, y),
        })
    }

    fn tap(x: i32, y: i32) -> Event {
        Event::Gesture(GestureEvent::Tap(Point::new(x, y)))
    }

    #[tokio::test]
    async fn tap_inside_emits_tapped() {
        let mut button = placed_button();
        let mut ctx = Ctx::<Tapped>::new();

        let handled = dispatch(&mut button, &tap(10, 10), &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs, vec![Tapped]);
    }

    #[tokio::test]
    async fn disabled_button_consumes_the_tap_without_emitting() {
        let mut button = Button::new(Content::Text("Save".to_owned())).disabled(true);
        button.rect = LaidOut::at(rect(100, 50));
        let mut ctx = Ctx::<Tapped>::new();

        let handled = dispatch(&mut button, &tap(10, 10), &mut ctx).await;

        assert!(handled);
        assert!(ctx.outputs.is_empty());
    }

    #[tokio::test]
    async fn tap_outside_is_not_handled() {
        let mut button = placed_button();
        let mut ctx = Ctx::new();

        let handled = dispatch(&mut button, &tap(500, 500), &mut ctx).await;

        assert!(!handled);
        assert!(ctx.outputs.is_empty());
    }

    #[tokio::test]
    async fn release_outside_the_button_ends_the_press() {
        let mut button = placed_button();
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut button, &finger(FingerStatus::Down, 10, 10), &mut ctx).await);
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::FastMono, true)]);
        assert!(button.captures_pointer());

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        assert!(dispatch(&mut button, &finger(FingerStatus::Up, 500, 500), &mut ctx).await);
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::Gui, true)]);
        assert!(!button.captures_pointer());
    }

    #[tokio::test]
    async fn another_finger_lifting_does_not_end_the_press() {
        let mut button = placed_button();
        dispatch(
            &mut button,
            &finger(FingerStatus::Down, 10, 10),
            &mut Ctx::new(),
        )
        .await;

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        let other = finger_with_id(1, FingerStatus::Up, 500, 500);
        assert!(!dispatch(&mut button, &other, &mut ctx).await);
        assert!(ctx.pass.paints.is_empty());
        assert!(button.captures_pointer());

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        assert!(dispatch(&mut button, &finger(FingerStatus::Up, 10, 10), &mut ctx).await);
        assert!(!button.captures_pointer());
    }

    #[tokio::test]
    async fn press_and_release_each_repaint_once_without_a_cleanup_flash() {
        let mut button = placed_button();
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut button, &finger(FingerStatus::Down, 10, 10), &mut ctx).await);
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::FastMono, true)]);
        assert!(ctx.pass.flashes.is_empty());

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        assert!(dispatch(&mut button, &finger(FingerStatus::Up, 10, 10), &mut ctx).await);
        assert_eq!(ctx.pass.paints, vec![paint(UpdateMode::Gui, true)]);
        assert!(ctx.pass.flashes.is_empty());
    }

    #[tokio::test]
    async fn pressing_inverts_the_label_and_releasing_restores_it() {
        let mut button = placed_button();
        let mut ctx = Ctx::new();

        dispatch(&mut button, &finger(FingerStatus::Down, 10, 10), &mut ctx).await;
        assert_eq!(
            button.label.as_ref().unwrap().color(),
            TEXT_INVERTED_HARD[1]
        );

        let mut ctx = Ctx::with_pass(Pass {
            captured: true,
            ..Pass::default()
        });
        dispatch(&mut button, &finger(FingerStatus::Up, 10, 10), &mut ctx).await;
        assert_eq!(button.label.as_ref().unwrap().color(), TEXT_NORMAL[1]);
    }

    #[tokio::test]
    async fn disabling_greys_out_the_label_and_the_icon() {
        let mut text = placed_button();
        text.set_disabled(true);
        assert_eq!(text.label.as_ref().unwrap().color(), TEXT_NORMAL[2]);

        let mut icon = Button::new(Content::Icon(IconName::Plus));
        assert_eq!(icon.icon.as_ref().unwrap().color(), TEXT_NORMAL[1]);
        icon.set_disabled(true);
        assert_eq!(icon.icon.as_ref().unwrap().color(), TEXT_NORMAL[2]);
        icon.set_disabled(false);
        assert_eq!(icon.icon.as_ref().unwrap().color(), TEXT_NORMAL[1]);
    }

    #[tokio::test]
    async fn button_fills_the_rectangle_it_is_laid_out_in_at_every_resolution() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let mut button = placed_button();
            layout
                .compute(&mut button, rect(width, height), &mut context)
                .expect("layout succeeds");

            let placed = *button.rect();
            assert_eq!(
                (
                    placed.min.x,
                    placed.min.y,
                    placed.width() as i32,
                    placed.height() as i32
                ),
                (0, 0, width, height),
                "button at {width}x{height}"
            );
        }
    }

    #[tokio::test]
    async fn content_is_centred_in_the_button_at_every_resolution() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let mut button = Button::new(Content::Icon(IconName::Plus));
            layout
                .compute(&mut button, rect(width, height), &mut context)
                .expect("layout succeeds");

            let placed = *button.icon.as_ref().unwrap().rect();
            let label = format!("{width}x{height}");
            assert!(
                placed.min.x >= 0 && placed.max.x <= width,
                "inside at {label}"
            );
            assert!(
                placed.min.y >= 0 && placed.max.y <= height,
                "inside at {label}"
            );
            assert!(
                (placed.min.x + placed.max.x - width).abs() <= 1,
                "horizontal centre at {label}"
            );
            assert!(
                (placed.min.y + placed.max.y - height).abs() <= 1,
                "vertical centre at {label}"
            );
        }
    }
}
