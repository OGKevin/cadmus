use super::THICKNESS_MEDIUM;
use super::{
    Bus, EntryId, Event, Hub, ID_FEEDER, Id, KeyboardEvent, RenderData, RenderQueue, TextKind,
    View, ViewId,
};
use crate::color::{BLACK, TEXT_NORMAL};
use crate::device::{AppContext, DeviceIdentity};
use crate::font::{FONT_SIZES, Fonts, NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::{BorderSpec, LinearDir, Point, Rectangle, halves};
use crate::gesture::GestureEvent;
use crate::unit::scale_by_dpi;

pub struct InputField {
    id: Id,
    pub rect: Rectangle,
    children: Vec<Box<dyn View>>,
    view_id: ViewId,
    text: String,
    partial: String,
    placeholder: String,
    cursor: usize,
    border: bool,
    focused: bool,
}

fn closest_char_boundary(text: &str, index: usize, dir: LinearDir) -> Option<usize> {
    match dir {
        LinearDir::Backward => {
            if index == 0 {
                return Some(index);
            }
            (0..index).rev().find(|&i| text.is_char_boundary(i))
        }
        LinearDir::Forward => {
            if index == text.len() {
                return Some(index);
            }
            (index + 1..=text.len()).find(|&i| text.is_char_boundary(i))
        }
    }
}

fn char_position(text: &str, index: usize) -> Option<usize> {
    text.char_indices().map(|(i, _)| i).position(|i| i == index)
}

fn word_boundary(text: &str, index: usize, dir: LinearDir) -> usize {
    match dir {
        LinearDir::Backward => {
            if index == 0 {
                return index;
            }
            text[..index]
                .rfind(|c: char| !c.is_alphanumeric())
                .and_then(|prev_index| {
                    closest_char_boundary(text, prev_index, LinearDir::Forward).map(|next_index| {
                        if index != next_index {
                            next_index
                        } else {
                            word_boundary(text, prev_index, dir)
                        }
                    })
                })
                .unwrap_or(0)
        }
        LinearDir::Forward => {
            if index == text.len() {
                return index;
            }
            text[index..]
                .find(|c: char| !c.is_alphanumeric())
                .map(|next_index| {
                    if next_index == 0 {
                        word_boundary(text, index + 1, dir)
                    } else {
                        index + next_index
                    }
                })
                .unwrap_or_else(|| text.len())
        }
    }
}

// TODO: hidden chars (password…)
impl InputField {
    pub fn new(rect: Rectangle, view_id: ViewId) -> InputField {
        InputField {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            view_id,
            text: "".to_string(),
            partial: "".to_string(),
            placeholder: "".to_string(),
            cursor: 0,
            border: true,
            focused: false,
        }
    }

    pub fn border(mut self, border: bool) -> InputField {
        self.border = border;
        self
    }

    pub fn placeholder(mut self, placeholder: &str) -> InputField {
        self.placeholder = placeholder.to_string();
        self
    }

    pub fn text(mut self, text: &str, context: &mut AppContext) -> InputField {
        self.text = text.to_string();
        self.cursor = self.text.len();
        context.record_input(text, self.view_id);
        self
    }

    pub fn set_text(
        &mut self,
        text: &str,
        move_cursor: bool,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if self.text != text {
            self.text = text.to_string();
            context.record_input(text, self.view_id);
            if move_cursor {
                self.cursor = self.text.len();
            }
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }
    }

    pub fn text_before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    fn char_move(&mut self, dir: LinearDir) {
        if let Some(index) = closest_char_boundary(&self.text, self.cursor, dir) {
            self.cursor = index;
        }
    }

    fn char_delete(&mut self, dir: LinearDir) {
        match dir {
            LinearDir::Backward if self.cursor > 0 => {
                if let Some(index) = closest_char_boundary(&self.text, self.cursor, dir) {
                    self.cursor = index;
                    self.text.remove(index);
                }
            }
            LinearDir::Forward if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            _ => (),
        }
    }

    fn word_move(&mut self, dir: LinearDir) {
        self.cursor = word_boundary(&self.text, self.cursor, dir);
    }

    fn word_delete(&mut self, dir: LinearDir) {
        let next_cursor = word_boundary(&self.text, self.cursor, dir);
        match dir {
            LinearDir::Backward => {
                self.text.drain(next_cursor..self.cursor);
                self.cursor = next_cursor;
            }
            LinearDir::Forward => {
                self.text.drain(self.cursor..next_cursor);
            }
        }
    }

    fn extremum_move(&mut self, dir: LinearDir) {
        match dir {
            LinearDir::Backward => self.cursor = 0,
            LinearDir::Forward => self.cursor = self.text.len(),
        }
    }

    fn extremum_delete(&mut self, dir: LinearDir) {
        match dir {
            LinearDir::Backward => {
                self.text.drain(0..self.cursor);
                self.cursor = 0;
            }
            LinearDir::Forward => {
                let len = self.text.len();
                self.text.drain(self.cursor..len);
            }
        }
    }

    fn index_from_position(&self, position: Point, fonts: &mut Fonts, dpi: u16) -> usize {
        if self.text.is_empty() {
            return 0;
        }
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let padding = font.em() as i32;
        let max_width = self.rect.width().saturating_sub(2 * padding as u32) as i32;
        let mut plan = font.plan(&self.text, None, Some(&["-liga".to_string()]));
        let index =
            char_position(&self.text, self.cursor).unwrap_or_else(|| self.text.chars().count());
        let lower_index = font.crop_around(&mut plan, index, max_width);
        lower_index.saturating_sub(1)
            + plan.index_from_advance(position.x - self.rect.min.x - padding)
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for InputField {}

#[async_trait::async_trait(?Send)]
impl View for InputField {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                if !self.focused {
                    hub.send((Event::Focus(Some(self.view_id))).into()).ok();
                } else {
                    let index =
                        self.index_from_position(center, &mut context.fonts, context.device.dpi());
                    self.cursor = self
                        .text
                        .char_indices()
                        .nth(index)
                        .map(|(i, _)| i)
                        .unwrap_or_else(|| self.text.len());
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
                }
                true
            }
            Event::Gesture(GestureEvent::HoldFingerShort(center, _))
                if self.rect.includes(center) =>
            {
                hub.send((Event::ToggleInputHistoryMenu(self.view_id, self.rect)).into())
                    .ok();
                true
            }
            Event::Focus(id_opt) => {
                #[cfg(feature = "tracing")]
                tracing::trace!(
                    "InputField {:?} received focus event with id {:?}",
                    self.view_id,
                    id_opt,
                );

                let focused = id_opt.is_some() && id_opt.unwrap() == self.view_id;
                if self.focused != focused {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(
                        "InputField {:?} focus state changed to {:?}",
                        self.view_id,
                        focused,
                    );
                    self.focused = focused;
                    rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
                }
                false
            }
            Event::Keyboard(kbd_evt) if self.focused => {
                match kbd_evt {
                    KeyboardEvent::Append(c) => {
                        self.text.insert(self.cursor, c);
                        self.partial.clear();
                        if let Some(index) =
                            closest_char_boundary(&self.text, self.cursor, LinearDir::Forward)
                        {
                            self.cursor = index;
                        }
                    }
                    KeyboardEvent::Partial(c) => {
                        self.partial.push(c);
                    }
                    KeyboardEvent::Move { target, dir } => match target {
                        TextKind::Char => self.char_move(dir),
                        TextKind::Word => self.word_move(dir),
                        TextKind::Extremum => self.extremum_move(dir),
                    },
                    KeyboardEvent::Delete { target, dir } => match target {
                        TextKind::Char => self.char_delete(dir),
                        TextKind::Word => self.word_delete(dir),
                        TextKind::Extremum => self.extremum_delete(dir),
                    },
                    KeyboardEvent::Submit => {
                        bus.push_back(Event::Submit(self.view_id, self.text.clone()));
                        context.record_input(&self.text, self.view_id);
                    }
                    KeyboardEvent::Arrow(_)
                    | KeyboardEvent::Tab
                    | KeyboardEvent::Escape
                    | KeyboardEvent::Control(_) => return false,
                };
                rq.add(RenderData::no_wait(self.id, self.rect, UpdateMode::Gui));
                true
            }
            Event::Select(EntryId::SetInputText(view_id, ref text)) => {
                if self.view_id == view_id {
                    self.set_text(text, true, rq, context);
                    if !self.focused {
                        bus.push_back(Event::Submit(self.view_id, self.text.clone()));
                    }
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, context: &mut AppContext, _rect: Rectangle) {
        let (fb, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let padding = font.em() as i32;
        let x_height = font.x_heights.0 as i32;
        let cursor_height = 2 * x_height;
        let max_width = self.rect.width().saturating_sub(2 * padding as u32) as i32;

        fb.draw_rectangle(&self.rect, TEXT_NORMAL[0]);

        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;

        if self.border {
            fb.draw_rectangle_outline(
                &self.rect,
                &BorderSpec {
                    thickness: thickness as u16,
                    color: BLACK,
                },
            );
        }

        let (mut plan, foreground) = if self.text.is_empty() {
            (
                font.plan(&self.placeholder, Some(max_width), None),
                TEXT_NORMAL[2],
            )
        } else {
            (
                font.plan(&self.text, None, Some(&["-liga".to_string()])),
                TEXT_NORMAL[1],
            )
        };

        let dy = (self.rect.height() as i32 - x_height) / 2;
        let pt = pt!(self.rect.min.x + padding, self.rect.max.y - dy);

        let mut index =
            char_position(&self.text, self.cursor).unwrap_or_else(|| self.text.chars().count());
        let lower_index = font.crop_around(&mut plan, index, max_width);

        font.render(fb, foreground, &plan, pt);

        if !self.focused {
            return;
        }

        if lower_index > 0 {
            index += 1;
        }

        let mut dx = plan.total_advance(index - lower_index);

        let (small_dy, big_dy) = halves(self.rect.height() as i32 - cursor_height);

        if self.text.is_empty() {
            dx -= 3 * thickness;
        }

        fb.draw_rectangle(
            &rect![
                self.rect.min.x + padding + dx,
                self.rect.min.y + small_dy,
                self.rect.min.x + padding + dx + thickness,
                self.rect.max.y - big_dy
            ],
            BLACK,
        );

        if !self.partial.is_empty() {
            let font = font_from_style(fonts, &NORMAL_STYLE.with_size(FONT_SIZES[0]), dpi);
            let x_height = font.x_heights.0 as i32;
            let plan = font.plan(&self.partial, None, None);
            let pt = pt!(
                self.rect.min.x + padding + dx + 3 * thickness,
                self.rect.max.y - big_dy + x_height
            );
            font.render(fb, TEXT_NORMAL[1], &plan, pt);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::Dir;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unsupported_keyboard_events_propagate_without_redrawing() {
        let mut input = InputField::new(Rectangle::default(), ViewId::SearchBar);
        input.focused = true;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus = Bus::new();
        let mut render_queue = RenderQueue::new();
        let mut context = create_test_context().await;

        for keyboard_event in [
            KeyboardEvent::Arrow(Dir::North),
            KeyboardEvent::Tab,
            KeyboardEvent::Escape,
            KeyboardEvent::Control('c'),
        ] {
            assert!(
                !input
                    .handle_event(
                        &Event::Keyboard(keyboard_event),
                        &hub,
                        &mut bus,
                        &mut render_queue,
                        &mut context,
                    )
                    .await
            );
        }

        assert!(render_queue.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn supported_keyboard_events_are_handled_and_redrawn() {
        let mut input = InputField::new(Rectangle::default(), ViewId::SearchBar);
        input.focused = true;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus = Bus::new();
        let mut render_queue = RenderQueue::new();
        let mut context = create_test_context().await;

        assert!(
            input
                .handle_event(
                    &Event::Keyboard(KeyboardEvent::Append('x')),
                    &hub,
                    &mut bus,
                    &mut render_queue,
                    &mut context,
                )
                .await
        );

        assert_eq!(input.text, "x");
        assert_eq!(render_queue.len(), 1);
    }
}
