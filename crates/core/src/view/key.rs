use super::BORDER_RADIUS_LARGE;
use super::icon::load_icon_pixmap;
use super::{
    Bus, Event, Hub, ID_FEEDER, Id, KeyboardEvent, RenderData, RenderQueue, TextKind, View, ViewId,
};
use crate::color::{Color, KEYBOARD_BG, TEXT_INVERTED_HARD, TEXT_NORMAL};
use crate::device::{AppContext, DevicePaths};
use crate::font::{KBD_CHAR, KBD_LABEL, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::{CornerSpec, LinearDir, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{DeviceEvent, FingerStatus};
use crate::unit::scale_by_dpi;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum KeyKind {
    Output(char),
    Delete(LinearDir),
    Move(LinearDir),
    Shift,
    Return,
    Combine,
    Alternate,
    Tab,
    Escape,
    Control,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

impl<'de> Deserialize<'de> for KeyKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct FieldVisitor;

        const FIELDS: &[&str] = &[
            "Shift",
            "Sft",
            "Return",
            "Ret",
            "Alternate",
            "Alt",
            "Combine",
            "Cmb",
            "MoveFwd",
            "MoveF",
            "MF",
            "MoveBwd",
            "MoveB",
            "MB",
            "DelFwd",
            "DelF",
            "DF",
            "DelBwd",
            "DelB",
            "DB",
            "Space",
            "Spc",
            "Tab",
            "Escape",
            "Control",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
        ];

        impl<'de> Visitor<'de> for FieldVisitor {
            type Value = KeyKind;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a key name or a single character")
            }

            fn visit_str<E>(self, value: &str) -> Result<KeyKind, E>
            where
                E: de::Error,
            {
                match value {
                    "Shift" | "Sft" => Ok(KeyKind::Shift),
                    "Return" | "Ret" => Ok(KeyKind::Return),
                    "Alternate" | "Alt" => Ok(KeyKind::Alternate),
                    "Combine" | "Cmb" => Ok(KeyKind::Combine),
                    "MoveFwd" | "MoveF" | "MF" => Ok(KeyKind::Move(LinearDir::Forward)),
                    "MoveBwd" | "MoveB" | "MB" => Ok(KeyKind::Move(LinearDir::Backward)),
                    "DelFwd" | "DelF" | "DF" => Ok(KeyKind::Delete(LinearDir::Forward)),
                    "DelBwd" | "DelB" | "DB" => Ok(KeyKind::Delete(LinearDir::Backward)),
                    "Space" | "Spc" => Ok(KeyKind::Output(' ')),
                    "Tab" => Ok(KeyKind::Tab),
                    "Escape" => Ok(KeyKind::Escape),
                    "Control" => Ok(KeyKind::Control),
                    "ArrowUp" => Ok(KeyKind::ArrowUp),
                    "ArrowDown" => Ok(KeyKind::ArrowDown),
                    "ArrowLeft" => Ok(KeyKind::ArrowLeft),
                    "ArrowRight" => Ok(KeyKind::ArrowRight),
                    _ => {
                        if value.chars().count() != 1 {
                            return Err(serde::de::Error::unknown_field(value, FIELDS));
                        }
                        value
                            .chars()
                            .next()
                            .map(KeyKind::Output)
                            .ok_or_else(|| serde::de::Error::custom("impossible"))
                    }
                }
            }
        }

        deserializer.deserialize_identifier(FieldVisitor)
    }
}

#[derive(Clone, Debug)]
pub enum KeyLabel {
    Char(char),
    Text(String),
    Icon(&'static str),
}

impl KeyKind {
    pub fn is_variable_output(&self) -> bool {
        matches!(self, KeyKind::Output(ch) if *ch != ' ')
    }

    pub fn label(self, ratio: f32) -> KeyLabel {
        match self {
            KeyKind::Output(ch) => KeyLabel::Char(ch),
            KeyKind::Tab => KeyLabel::Text(crate::fl!("keyboard-key-tab")),
            KeyKind::Escape => KeyLabel::Text(crate::fl!("keyboard-key-escape")),
            KeyKind::Control => KeyLabel::Text(crate::fl!("keyboard-key-control")),
            KeyKind::ArrowUp => KeyLabel::Text(crate::fl!("keyboard-key-arrow-up")),
            KeyKind::ArrowDown => KeyLabel::Text(crate::fl!("keyboard-key-arrow-down")),
            KeyKind::ArrowLeft => KeyLabel::Text(crate::fl!("keyboard-key-arrow-left")),
            KeyKind::ArrowRight => KeyLabel::Text(crate::fl!("keyboard-key-arrow-right")),
            KeyKind::Delete(dir) => match dir {
                LinearDir::Forward => KeyLabel::Icon("delete-forward"),
                LinearDir::Backward => KeyLabel::Icon("delete-backward"),
            },
            KeyKind::Move(dir) => match dir {
                LinearDir::Forward => KeyLabel::Icon(if ratio <= 1.0 {
                    "move-forward-short"
                } else {
                    "move-forward"
                }),
                LinearDir::Backward => KeyLabel::Icon(if ratio <= 1.0 {
                    "move-backward-short"
                } else {
                    "move-backward"
                }),
            },
            KeyKind::Shift => {
                if ratio < 2.0 {
                    KeyLabel::Icon("shift")
                } else {
                    KeyLabel::Text(crate::fl!("keyboard-key-shift"))
                }
            }
            KeyKind::Return => {
                if ratio < 2.0 {
                    KeyLabel::Icon("return")
                } else {
                    KeyLabel::Text(crate::fl!("keyboard-key-return"))
                }
            }
            KeyKind::Combine => {
                if ratio <= 1.0 {
                    KeyLabel::Icon("combine")
                } else {
                    KeyLabel::Text(crate::fl!("keyboard-key-combine"))
                }
            }
            KeyKind::Alternate => {
                if ratio <= 1.0 {
                    KeyLabel::Icon("alternate")
                } else {
                    KeyLabel::Text(crate::fl!("keyboard-key-alternate"))
                }
            }
        }
    }
}

pub struct Key {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    kind: KeyKind,
    pressure: u8,
    active: bool,
}

impl Key {
    pub fn new(rect: Rectangle, kind: KeyKind) -> Key {
        Key {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            kind,
            pressure: 0,
            active: false,
        }
    }

    pub fn kind(&self) -> &KeyKind {
        &self.kind
    }

    pub fn update(&mut self, kind: KeyKind, rq: &mut RenderQueue) {
        self.kind = kind;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }

    pub fn release(&mut self, rq: &mut RenderQueue) {
        self.pressure = 0;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }

    pub fn lock(&mut self) {
        self.pressure = 2;
    }

    /// Whether the key was engaged via [`Key::lock`].
    #[cfg(test)]
    pub fn is_locked(&self) -> bool {
        self.pressure == 2
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Key {}

#[async_trait::async_trait(?Send)]
impl View for Key {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, _context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Device(DeviceEvent::Finger {
                status, position, ..
            }) => match status {
                FingerStatus::Down if self.rect.includes(position) => {
                    self.active = true;
                    rq.add(RenderData::no_wait(self.id, self.rect, UpdateMode::Fast));
                    true
                }
                FingerStatus::Up if self.active => {
                    self.active = false;
                    rq.add(RenderData::no_wait(self.id, self.rect, UpdateMode::Gui));
                    true
                }
                _ => false,
            },
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                match self.kind {
                    KeyKind::Shift | KeyKind::Alternate | KeyKind::Combine | KeyKind::Control => {
                        if self.kind == KeyKind::Combine {
                            self.pressure = (self.pressure + 2) % 4;
                        } else {
                            self.pressure = (self.pressure + 1) % 3;
                        }
                        rq.add(RenderData::no_wait(self.id, self.rect, UpdateMode::Gui));
                    }
                    _ => (),
                }
                bus.push_back(Event::Key(self.kind));
                true
            }
            Event::Gesture(GestureEvent::HoldFingerShort(center, ..))
                if self.rect.includes(center) =>
            {
                match self.kind {
                    KeyKind::Delete(dir) => {
                        hub.send(
                            (Event::Keyboard(KeyboardEvent::Delete {
                                target: TextKind::Word,
                                dir,
                            }))
                            .into(),
                        )
                        .ok();
                    }
                    KeyKind::Move(dir) => {
                        hub.send(
                            (Event::Keyboard(KeyboardEvent::Move {
                                target: TextKind::Word,
                                dir,
                            }))
                            .into(),
                        )
                        .ok();
                    }
                    KeyKind::Output(' ') => {
                        hub.send((Event::ToggleNear(ViewId::KeyboardLayoutMenu, self.rect)).into())
                            .ok();
                    }
                    _ => (),
                };
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let install_dir = context.device.install_dir();
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, KEYBOARD_BG);
        let scheme: [Color; 3] = if self.active ^ (self.pressure == 2) {
            TEXT_INVERTED_HARD
        } else {
            TEXT_NORMAL
        };

        let border_radius = scale_by_dpi(BORDER_RADIUS_LARGE, dpi) as i32;
        fb.draw_rounded_rectangle(&self.rect, &CornerSpec::Uniform(border_radius), scheme[0]);
        let ratio = self.rect.width() as f32 / self.rect.height() as f32;

        match self.kind.label(ratio) {
            KeyLabel::Char(ch) => {
                let font = font_from_style(fonts, &KBD_CHAR, dpi);
                let plan = font.plan(&ch.to_string(), None, None);
                let dx = (self.rect.width() as i32 - plan.width) / 2;
                let dy = (self.rect.height() - font.x_heights.0) as i32 / 2;
                let pt = pt!(self.rect.min.x + dx, self.rect.max.y - dy);
                font.render(fb, scheme[1], &plan, pt);
            }
            KeyLabel::Text(label) => {
                let font = font_from_style(fonts, &KBD_LABEL, dpi);
                let mut plan = font.plan(&label, None, None);
                let letter_spacing = scale_by_dpi(4.0, dpi) as i32;
                plan.space_out(letter_spacing);
                let dx = (self.rect.width() as i32 - plan.width) / 2;
                let dy = (self.rect.height() - font.x_heights.1) as i32 / 2;
                let pt = pt!(self.rect.min.x + dx, self.rect.max.y - dy);
                font.render(fb, scheme[1], &plan, pt);
            }
            KeyLabel::Icon(name) => {
                let pixmap = load_icon_pixmap(name, dpi, &install_dir).unwrap();
                let dx = (self.rect.width() as i32 - pixmap.width as i32) / 2;
                let dy = (self.rect.height() as i32 - pixmap.height as i32) / 2;
                let pt = self.rect.min + pt!(dx, dy);
                fb.draw_blended_pixmap(&pixmap, pt, scheme[1]);
            }
        }
    }

    fn rect(&self) -> &Rectangle {
        &self.rect
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        &mut self.rect
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        &self.children
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        &mut self.children
    }

    fn id(&self) -> Id {
        self.id
    }
}
