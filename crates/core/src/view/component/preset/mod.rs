//! The saved frontlight presets as a paged row of times.
//!
//! A preset is drawn as its time of day. A finger down inverts it until that
//! finger lifts. A tap loads it, and a short hold asks the owner for the menu
//! that removes it. The presets fill a row and turn in pages.
//!
//! The sizes come from the normal font. A preset is four x-heights tall and an
//! em wider than its text, and presets are separated by an em. The font is known
//! only at layout time, so the list builds its presets in
//! [`Component::laid_out`], once the metrics are read.

use taffy::{
    AlignItems, Dimension, JustifyContent, LengthPercentage, LengthPercentageAuto, Size, Style,
};

use crate::color::{TEXT_INVERTED_HARD, TEXT_NORMAL};
use crate::device::AppContext;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::geom::{CornerSpec, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{DeviceEvent, FingerStatus};
use crate::settings::LightPreset;
use crate::unit::scale_by_dpi;
use crate::view::{BORDER_RADIUS_MEDIUM, Event};

use super::{Component, Ctx, Label, LaidOut, Paged, PagedOutput};

/// What one preset reports to its owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PresetOutput {
    /// The preset was tapped, to be loaded.
    Load,
    /// The preset was held. The rectangle is the preset's own, so the owner can
    /// place a menu beside it.
    Menu(Rectangle),
}

/// What a presets list reports to its owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PresetsOutput {
    /// The preset at this index over all presets was tapped, to be loaded.
    Load(usize),
    /// The preset at this index over all presets was held. The rectangle is the
    /// preset's own, so the owner can place a menu beside it.
    Menu(Rectangle, usize),
    /// The user turned to the page at this zero-based index.
    Page(usize),
}

/// The sizes that a preset is laid out with, read from the normal font.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    em: f32,
    x_height: f32,
}

/// One saved preset, drawn as its time of day.
///
/// The label is a child, centred in the preset by the preset's own style.
/// The preset draws only its background, inverted while a finger is on it.
#[derive(crate::view::component::Component)]
pub struct Preset {
    #[rect]
    rect: LaidOut,
    #[child]
    label: Label,
    /// The finger that holds the preset down.
    finger: Option<i32>,
    metrics: Option<Metrics>,
}

impl Preset {
    fn new(name: String, metrics: Option<Metrics>) -> Self {
        Self {
            rect: LaidOut::default(),
            label: Label::new(name),
            finger: None,
            metrics,
        }
    }

    fn set_finger(&mut self, finger: Option<i32>) {
        self.finger = finger;
        let color = if finger.is_some() {
            TEXT_INVERTED_HARD[1]
        } else {
            TEXT_NORMAL[1]
        };
        self.label.set_color(color);
    }
}

impl Component for Preset {
    type Output = PresetOutput;

    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<PresetOutput>) -> bool {
        match evt {
            Event::Device(DeviceEvent::Finger { id, status, .. }) => match status {
                FingerStatus::Down => {
                    self.set_finger(Some(*id));
                    ctx.request_paint(UpdateMode::FastMono);
                    true
                }
                FingerStatus::Up if self.finger == Some(*id) => {
                    self.set_finger(None);
                    ctx.request_paint(UpdateMode::Gui);
                    true
                }
                _ => false,
            },
            Event::Gesture(GestureEvent::Tap(_)) => {
                ctx.emit(PresetOutput::Load);
                true
            }
            Event::Gesture(GestureEvent::HoldFingerShort(..)) => {
                ctx.emit(PresetOutput::Menu(*self.rect));
                true
            }
            _ => false,
        }
    }

    fn render(&self, context: &mut AppContext) {
        let (fb, _, dpi) = context.framebuffer_and_fonts();
        let (scheme, radius) = if self.finger.is_some() {
            (
                TEXT_INVERTED_HARD,
                scale_by_dpi(BORDER_RADIUS_MEDIUM, dpi) as i32,
            )
        } else {
            (TEXT_NORMAL, 0)
        };
        fb.draw_rounded_rectangle(&self.rect, &CornerSpec::Uniform(radius), scheme[0]);
    }

    fn style(&self) -> Style {
        let Some(metrics) = self.metrics else {
            return Style {
                flex_shrink: 0.0,
                ..Style::default()
            };
        };
        let side = LengthPercentage::length(metrics.em / 2.0);
        Style {
            flex_shrink: 0.0,
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(4.0 * metrics.x_height),
            },
            padding: taffy::Rect {
                left: side,
                right: side,
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Style::default()
        }
    }

    fn captures_pointer(&self) -> bool {
        self.finger.is_some()
    }
}

/// The saved frontlight presets, on pages of a row.
///
/// The list is sized by its own style, which the owner sets with
/// [`PresetsList::with_style`]. Its pages fill that box.
#[derive(crate::view::component::Component)]
pub struct PresetsList {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_paged)]
    paged: Paged<Preset>,
    style: Style,
    names: Vec<String>,
    dpi: u16,
    metrics: Option<Metrics>,
}

impl PresetsList {
    /// A list of the given presets, for a device at the given dpi.
    pub fn new(presets: &[LightPreset], dpi: u16) -> Self {
        let names = names_of(presets);
        let paged = Paged::new(preset_items(&names, None)).with_style(Style {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            flex_basis: Dimension::length(0.0),
            min_size: Size {
                width: LengthPercentageAuto::length(0.0),
                height: LengthPercentageAuto::auto(),
            },
            ..Style::default()
        });
        Self {
            rect: LaidOut::default(),
            paged,
            style: Style::default(),
            names,
            dpi,
            metrics: None,
        }
    }

    /// Replaces the taffy style that places the list in its parent. The caller relayouts.
    pub fn with_style(self, style: Style) -> Self {
        Self { style, ..self }
    }

    /// Starts on the given page. The layout keeps it in range.
    pub fn with_page(self, page: usize) -> Self {
        Self {
            paged: self.paged.with_page(page),
            ..self
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(output = ?output)))]
    async fn on_paged(&mut self, output: PagedOutput<PresetOutput>, ctx: &mut Ctx<PresetsOutput>) {
        match output {
            PagedOutput::Item(index, PresetOutput::Load) => {
                ctx.emit(PresetsOutput::Load(index));
            }
            PagedOutput::Item(index, PresetOutput::Menu(rect)) => {
                ctx.emit(PresetsOutput::Menu(rect, index));
            }
            PagedOutput::Page(page) => ctx.emit(PresetsOutput::Page(page)),
        }
    }
}

fn names_of(presets: &[LightPreset]) -> Vec<String> {
    presets.iter().map(LightPreset::name).collect()
}

fn preset_items(names: &[String], metrics: Option<Metrics>) -> Vec<Preset> {
    names
        .iter()
        .map(|name| Preset::new(name.clone(), metrics))
        .collect()
}

impl Component for PresetsList {
    type Output = PresetsOutput;

    fn style(&self) -> Style {
        self.style.clone()
    }

    fn laid_out(&mut self, context: &mut AppContext) -> bool {
        let (_, fonts, _) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, self.dpi);
        let metrics = Metrics {
            em: f32::from(font.em()),
            x_height: font.x_heights.0 as f32,
        };
        if self.metrics == Some(metrics) {
            return false;
        }
        self.metrics = Some(metrics);
        self.paged.set_gap(metrics.em as i32);
        let items = preset_items(&self.names, Some(metrics));
        self.paged.set_items(items);
        true
    }
}

#[cfg(test)]
impl PresetsList {
    pub(crate) fn visible_presets(&self) -> &[Preset] {
        self.paged.visible_items()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::frontlight::LightLevels;
    use crate::geom::{Dir, Point};
    use crate::view::component::layout::Layout;
    use crate::view::component::{KOBO_SCREENS, Paint, dispatch};

    fn presets(count: usize) -> Vec<LightPreset> {
        (0..count)
            .map(|index| LightPreset {
                timestamp: (index as u16) * 60,
                lightsensor_level: None,
                frontlight_levels: LightLevels::default(),
            })
            .collect()
    }

    fn bounds(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn relayout(list: &mut PresetsList, bounds: Rectangle, context: &mut AppContext) {
        Layout::new()
            .compute(list, bounds, context)
            .expect("layout succeeds");
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn finger(status: FingerStatus, point: Point) -> Event {
        Event::Device(DeviceEvent::Finger {
            id: 0,
            time: 0.0,
            status,
            position: point,
        })
    }

    #[tokio::test]
    async fn every_preset_is_inside_the_list_at_every_resolution() {
        let mut context = create_test_context().await;
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            for count in [1, 5, 20] {
                let mut list = PresetsList::new(&presets(count), 300);
                let area = bounds(width, height);
                relayout(&mut list, area, &mut context);
                let metrics = list.metrics.expect("metrics are read at layout");
                let visible = list.paged.visible_items();
                assert!(!visible.is_empty(), "{count} presets at {width}x{height}");

                for (index, preset) in visible.iter().enumerate() {
                    assert!(
                        area.contains(&preset.rect),
                        "{count} presets at {width}x{height}: {:?} leaves {area:?}",
                        preset.rect
                    );
                    assert_eq!(
                        preset.rect.max.y - preset.rect.min.y,
                        (4.0 * metrics.x_height) as i32,
                        "{count} presets at {width}x{height}: height is four x-heights"
                    );
                    for other in &visible[index + 1..] {
                        assert!(
                            !preset.rect.overlaps(&other.rect),
                            "{count} presets at {width}x{height}: {:?} overlaps {:?}",
                            preset.rect,
                            other.rect
                        );
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn tapping_a_preset_loads_it() {
        let mut context = create_test_context().await;
        let mut list = PresetsList::new(&presets(3), 300);
        relayout(&mut list, bounds(600, 800), &mut context);
        let second = *list.paged.visible_items()[1].rect;

        let mut ctx = Ctx::new();
        let tap = Event::Gesture(GestureEvent::Tap(center(&second)));
        let handled = dispatch(&mut list, &tap, &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs, vec![PresetsOutput::Load(1)]);
    }

    #[tokio::test]
    async fn holding_a_preset_asks_for_its_menu_with_its_rect() {
        let mut context = create_test_context().await;
        let mut list = PresetsList::new(&presets(3), 300);
        relayout(&mut list, bounds(600, 800), &mut context);
        let first = *list.paged.visible_items()[0].rect;

        let mut ctx = Ctx::new();
        let hold = Event::Gesture(GestureEvent::HoldFingerShort(center(&first), 0));
        let handled = dispatch(&mut list, &hold, &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs, vec![PresetsOutput::Menu(first, 0)]);
    }

    #[tokio::test]
    async fn a_finger_inverts_a_preset_until_it_lifts() {
        let mut preset = Preset::new("00:00".to_owned(), None);
        preset.rect = LaidOut::at(bounds(100, 50));
        let point = center(&preset.rect);
        let mut ctx = Ctx::new();

        assert!(dispatch(&mut preset, &finger(FingerStatus::Down, point), &mut ctx).await);
        assert_eq!(preset.finger, Some(0));
        assert!(Component::captures_pointer(&preset));
        assert!(
            ctx.pass
                .paints
                .iter()
                .any(|paint| paint.mode == UpdateMode::FastMono)
        );

        let mut ctx = Ctx::new();
        assert!(dispatch(&mut preset, &finger(FingerStatus::Up, point), &mut ctx).await);
        assert_eq!(preset.finger, None);
        assert!(!Component::captures_pointer(&preset));
        assert!(ctx.pass.paints.contains(&Paint {
            rect: *preset.rect,
            mode: UpdateMode::Gui,
            wait: true,
        }));
        assert!(ctx.pass.flashes.is_empty());
        assert!(ctx.outputs.is_empty());
    }

    #[tokio::test]
    async fn another_finger_lifting_keeps_a_preset_pressed() {
        let mut preset = Preset::new("00:00".to_owned(), None);
        preset.rect = LaidOut::at(bounds(100, 50));
        let point = center(&preset.rect);
        dispatch(
            &mut preset,
            &finger(FingerStatus::Down, point),
            &mut Ctx::new(),
        )
        .await;

        let other = Event::Device(DeviceEvent::Finger {
            id: 1,
            time: 0.0,
            status: FingerStatus::Up,
            position: point,
        });
        assert!(!dispatch(&mut preset, &other, &mut Ctx::new()).await);
        assert!(Component::captures_pointer(&preset));
    }

    fn swipe(dir: Dir, start: Point) -> Event {
        Event::Gesture(GestureEvent::Swipe {
            dir,
            start,
            end: start,
        })
    }

    #[tokio::test]
    async fn every_preset_is_reachable_by_turning_pages() {
        let mut context = create_test_context().await;
        let expected: Vec<String> = presets(20).iter().map(LightPreset::name).collect();
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let area = bounds(width, height);
            let start = center(&area);
            let mut list = PresetsList::new(&presets(20), 300);
            relayout(&mut list, area, &mut context);
            let mut names = Vec::new();
            loop {
                names.extend(
                    list.paged
                        .visible_items()
                        .iter()
                        .map(|preset| preset.label.text().to_owned()),
                );
                if list.paged.page() + 1 >= list.paged.page_count() {
                    break;
                }
                let mut ctx = Ctx::new();
                assert!(dispatch(&mut list, &swipe(Dir::West, start), &mut ctx).await);
                relayout(&mut list, area, &mut context);
            }
            assert_eq!(names, expected, "at {width}x{height}");
        }
    }

    #[tokio::test]
    async fn wide_narrow_wide_relayout_keeps_every_preset() {
        let mut context = create_test_context().await;
        let mut list = PresetsList::new(&presets(20), 300);

        async fn collect(
            list: &mut PresetsList,
            bounds: Rectangle,
            context: &mut AppContext,
        ) -> Vec<Vec<String>> {
            relayout(list, bounds, context);
            let mut pages = Vec::new();
            loop {
                let visible = list.paged.visible_items();
                for preset in visible {
                    assert!(
                        bounds.contains(&preset.rect),
                        "{:?} leaves {bounds:?}",
                        preset.rect
                    );
                }
                pages.push(
                    visible
                        .iter()
                        .map(|preset| preset.label.text().to_owned())
                        .collect(),
                );
                if list.paged.page() + 1 >= list.paged.page_count() {
                    break;
                }
                let mut ctx = Ctx::new();
                let start = center(&bounds);
                assert!(dispatch(list, &swipe(Dir::West, start), &mut ctx).await);
                relayout(list, bounds, context);
            }
            while list.paged.page() > 0 {
                let mut ctx = Ctx::new();
                let start = center(&bounds);
                assert!(dispatch(list, &swipe(Dir::East, start), &mut ctx).await);
                relayout(list, bounds, context);
            }
            pages
        }

        let wide = collect(&mut list, bounds(600, 800), &mut context).await;
        let narrow = collect(&mut list, bounds(300, 800), &mut context).await;
        let again = collect(&mut list, bounds(600, 800), &mut context).await;

        assert_eq!(again, wide);
        assert!(narrow.len() > wide.len(), "narrow width makes more pages");
        let mut seen = wide.iter().flatten().cloned().collect::<Vec<_>>();
        seen.sort();
        let mut expected: Vec<String> = presets(20).iter().map(LightPreset::name).collect();
        expected.sort();
        assert_eq!(seen, expected);
    }
}
