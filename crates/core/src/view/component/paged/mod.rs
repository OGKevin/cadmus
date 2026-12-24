//! A container that splits its items into pages by their laid-out size.
//!
//! [`Paged`] owns every item and shows only the current page, with controls
//! when there is more than one page. It does not guess the page size from one
//! item: the first layout pass places all items along the paging axis without
//! shrinking, [`Component::laid_out`] reads their lengths against the space the
//! container was given, and the split is fixed from those. Only the items of
//! the current page and the controls are shown afterwards, so the last page
//! never overflows.
//!
//! The row form ([`Paged::new`]) pages items left to right by width, with an
//! icon control at each end and swipes turning the page. The full-page form
//! ([`Paged::full_page`]) pages items top to bottom by height, stretches them
//! to the full width, and pins a Previous, position and Next footer to the
//! bottom when there is more than one page. Physical forward and backward
//! buttons turn full pages on press; swipes are ignored. The form decides the
//! axis, the controls and the input together.
//!
//! Settings lists are the next users of this container: any item type that
//! meets the contract on [`Paged`] can be paged in either form.

use std::convert::Infallible;
use std::ops::Range;

use taffy::{
    AlignItems, Dimension, Display, FlexDirection, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Rect, Size, Style,
};

use crate::color::{BLACK, WHITE};
use crate::device::{AppContext, DeviceIdentity};
use crate::fl;
use crate::framebuffer::UpdateMode;
use crate::geom::{CycleDir, Dir, Point, Rectangle};
use crate::gesture::GestureEvent;
use crate::icons::IconName;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
use crate::unit::scale_by_dpi;
use crate::view::{Event, SMALL_BAR_HEIGHT, THICKNESS_SMALL};

use super::{
    AnyComponent, Button, Children, Component, Content, Ctx, Label, LaidOut, Node, Stack, Tapped,
    hidden, node,
};

const PREVIOUS_ICON: IconName = IconName::AngleLeft;
const NEXT_ICON: IconName = IconName::AngleRight;

/// What a paged row reports to its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum PagedOutput<O> {
    /// The item at this index over all items reported `O`.
    Item(usize, O),
    /// The user turned to the page at this zero-based index.
    Page(usize),
}

/// The sizes read from a layout pass and the page split derived from them.
struct Measured {
    item_lengths: Vec<i32>,
    control_width: i32,
    pages: Vec<Range<usize>>,
}

/// The full-page footer sizes for one dpi.
#[derive(Clone, Copy, Default, PartialEq)]
struct FooterMetrics {
    dpi: u16,
    height: i32,
    button_height: f32,
    padding: f32,
    edge: f32,
}

impl FooterMetrics {
    fn new(dpi: u16) -> Self {
        let height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi);
        let padding = scale_by_dpi(32.0, dpi);
        Self {
            dpi,
            height: height as i32,
            button_height: (height - padding).max(0.0),
            padding,
            edge: scale_by_dpi(24.0, dpi),
        }
    }

    fn button_style(self) -> Style {
        Style {
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(self.button_height),
            },
            padding: Rect {
                left: LengthPercentage::length(self.padding),
                right: LengthPercentage::length(self.padding),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..Style::default()
        }
    }
}

/// The full-page footer behind its controls: a white band with a thin line on
/// top, sized for the dpi of the display.
///
/// It is a component declared after the items, so that it paints over an item
/// longer than a page and is offered input before it.
#[derive(Default, crate::view::component::Component)]
struct Footer {
    #[rect]
    rect: LaidOut,
    metrics: FooterMetrics,
}

impl Component for Footer {
    type Output = Infallible;

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            flex_shrink: 0.0,
            align_items: AlignItems::CENTER,
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(self.metrics.height as f32),
            },
            ..Style::default()
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?self.rect)))]
    fn render(&self, context: &mut AppContext) {
        let (fb, dpi) = context.framebuffer_with_dpi();
        fb.draw_rectangle(&self.rect, WHITE);
        let thickness = scale_by_dpi(THICKNESS_SMALL, dpi) as i32;
        let line = Rectangle::new(
            self.rect.min,
            Point::new(self.rect.max.x, self.rect.min.y + thickness),
        );
        fb.draw_rectangle(&line, BLACK);
    }

    fn opaque(&self) -> bool {
        true
    }
}

/// The two forms of [`Paged`], each fixing its axis, controls and input.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Row,
    FullPage,
}

impl Form {
    fn direction(self) -> FlexDirection {
        match self {
            Self::Row => FlexDirection::Row,
            Self::FullPage => FlexDirection::Column,
        }
    }

    fn available(self, rect: &Rectangle) -> i32 {
        match self {
            Self::Row => rect.width() as i32,
            Self::FullPage => rect.height() as i32,
        }
    }

    fn takes_swipes(self) -> bool {
        matches!(self, Self::Row)
    }

    fn takes_buttons(self) -> bool {
        matches!(self, Self::FullPage)
    }
}

/// A container that pages its items by their laid-out size.
///
/// The row form lays its children out as a row: the previous control, the items
/// of the current page, the next control. The controls sit at the two ends of
/// the row and the items are centred between them, so the controls do not move
/// when a page holds fewer items. Swipes left and right turn the page, taps on
/// the controls turn it, and physical page buttons are ignored. The container
/// splits the items into pages when it is laid out, in [`Component::laid_out`],
/// from the widths the items got, and asks for another layout pass when the
/// visible items change.
///
/// The full-page form lays the items out as a full-width column, top-aligned,
/// and pins a footer with a Previous control, the current page out of the page
/// count, and a Next control to the bottom when there is more than one page.
/// The footer has the small bar height for the dpi and a thin line on top; it is
/// absent when everything fits on one page, so the items may use its space.
/// Taps on the controls turn the page, physical forward and backward buttons
/// turn it on press, and swipes are ignored. [`Paged::set_paused`] stops the
/// buttons from turning the page while an overlay sits above the container.
///
/// What an item type `T` has to satisfy:
///
/// - for the row form, its width must not shrink (`flex_shrink: 0.0`), so that
///   its laid-out width is its natural width even when the row overflows, and
///   its width must not depend on the page it is on;
/// - for the full-page form, its height must not shrink (`flex_shrink: 0.0`),
///   and its height must not depend on the page it is on; the parent stretches
///   it to the full width of the column.
///
/// The container needs a definite length from its parent along its axis, for
/// instance by growing (`flex_grow: 1.0`) or by a percentage size: the pages are
/// split against it. An item longer than a page gets a page of its own. In the
/// full-page form with a footer it is cut off by the footer, which paints over it
/// and takes the taps in its area. The item keeps its length, so what reaches
/// past the bottom of the container is not clipped.
///
/// The output of an item is reported with its index over all items in
/// [`PagedOutput::Item`]. Turning the page repaints the container and marks the
/// layout dirty. A page turn is reported as [`PagedOutput::Page`], so the owner
/// can keep the page across a rebuild with [`Paged::with_page`]. Whoever
/// replaces the items with [`Paged::set_items`] must relayout.
#[derive(crate::view::component::Component)]
pub struct Paged<T: Children + 'static> {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_previous)]
    previous: Button,
    #[child(on = Self::on_item)]
    items: Vec<T>,
    #[child]
    footer: Footer,
    /// The full-page form's Previous. It is declared after the footer to paint
    /// over it. The row form keeps `previous`, declared before the items, so
    /// that its items paint over that control.
    #[child(on = Self::on_previous)]
    footer_previous: Button,
    #[child(on = Self::on_next)]
    next: Button,
    #[child]
    position: Label,
    style: Style,
    form: Form,
    gap: i32,
    page: usize,
    measured: Option<Measured>,
    widths_stale: bool,
    paused: bool,
}

/// A paging control. An automatic margin on the side of the items takes the free
/// space of the row, which pins the control to its own end.
fn control(icon: IconName, left: LengthPercentageAuto, right: LengthPercentageAuto) -> Button {
    Button::new(Content::Icon(icon)).with_style(Style {
        flex_shrink: 0.0,
        margin: Rect {
            left,
            right,
            top: LengthPercentageAuto::length(0.0),
            bottom: LengthPercentageAuto::length(0.0),
        },
        ..Style::default()
    })
}

impl<T: Children + 'static> Paged<T> {
    /// A row-form container that pages `items` by width, starting on the first
    /// page.
    pub fn new(items: Vec<T>) -> Self {
        let none = LengthPercentageAuto::length(0.0);
        let free = LengthPercentageAuto::auto();
        Self {
            rect: LaidOut::default(),
            previous: control(PREVIOUS_ICON, none, free),
            items,
            next: control(NEXT_ICON, free, none),
            position: Label::new(String::new()),
            style: Style::default(),
            form: Form::Row,
            gap: 0,
            page: 0,
            measured: None,
            widths_stale: false,
            paused: false,
            footer: Footer::default(),
            footer_previous: Button::new(Content::Icon(PREVIOUS_ICON)),
        }
    }

    /// A full-page container that pages `items` by height, starting on the first
    /// page.
    pub fn full_page(items: Vec<T>) -> Self {
        let position = fl!("paged-position", page = 1, pages = 1);
        Self {
            rect: LaidOut::default(),
            previous: Button::new(Content::Icon(PREVIOUS_ICON)),
            items,
            next: Button::new(Content::Text(fl!("paged-next"))),
            position: Label::new(position),
            style: Style::default(),
            form: Form::FullPage,
            gap: 0,
            page: 0,
            measured: None,
            widths_stale: false,
            paused: false,
            footer: Footer::default(),
            footer_previous: Button::new(Content::Text(fl!("paged-previous"))),
        }
    }

    /// Starts on `page` instead of the first page. The layout clamps it to the
    /// pages that the items split into.
    pub fn with_page(mut self, page: usize) -> Self {
        self.page = page;
        self
    }

    /// The taffy style that places the container in its parent.
    ///
    /// `display`, `flex_direction` and `gap` are overridden by the form. In the
    /// row form `align_items` and `justify_content` default to centre; in the
    /// full-page form they default to stretching the items to the full width and
    /// aligning them to the top.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The space in pixels between items, and between the items and the controls
    /// or footer.
    pub fn with_gap(mut self, gap: i32) -> Self {
        self.set_gap(gap);
        self
    }

    /// Sets the gap on a container already in use, as [`Paged::with_gap`] does.
    /// The caller relayouts.
    pub fn set_gap(&mut self, gap: i32) {
        self.gap = gap;
    }

    /// Stops the full-page form from turning on physical page buttons while an
    /// overlay sits above it; taps still turn the page. The caller repaints and
    /// relayouts if needed.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Replaces every item.
    ///
    /// The split is measured again on the next layout. The current page is kept
    /// as far as the new items allow, clamped to the item count now and to the
    /// new page count once the layout has split them. The caller relayouts and repaints.
    pub fn set_items(&mut self, items: Vec<T>) {
        self.page = self.page.min(items.len().saturating_sub(1));
        self.items = items;
        self.measured = None;
        self.widths_stale = true;
    }

    /// All items, in order.
    pub fn items(&self) -> &[T] {
        &self.items
    }

    /// All items mutably, for updating a row in place without changing its
    /// length along the paging axis. The caller repaints.
    pub fn items_mut(&mut self) -> &mut [T] {
        &mut self.items
    }

    /// The zero-based index of the current page.
    pub fn page(&self) -> usize {
        self.page
    }

    /// How many pages the items split into, or zero before the first layout.
    pub fn page_count(&self) -> usize {
        self.measured
            .as_ref()
            .map_or(0, |measured| measured.pages.len())
    }

    /// The items of the current page. Before the first layout, every item.
    pub fn visible_items(&self) -> &[T] {
        &self.items[self.visible()]
    }

    fn visible(&self) -> Range<usize> {
        match &self.measured {
            None => 0..self.items.len(),
            Some(measured) => measured.pages.get(self.page).cloned().unwrap_or(0..0),
        }
    }

    fn controls_shown(&self) -> bool {
        self.measured
            .as_ref()
            .is_none_or(|measured| measured.pages.len() > 1)
    }

    fn sync_controls(&mut self) {
        let last = self.page_count().saturating_sub(1);
        self.previous.set_disabled(self.page == 0);
        self.footer_previous.set_disabled(self.page == 0);
        self.next.set_disabled(self.page >= last);
        if self.form == Form::FullPage {
            let page = self.page + 1;
            let pages = self.page_count();
            let text = fl!("paged-position", page = page, pages = pages);
            if self.position.text() != text {
                self.position.set_text(text);
            }
        }
    }

    fn layout_state(&self) -> (Range<usize>, bool, usize, usize) {
        (
            self.visible(),
            self.controls_shown(),
            self.page,
            self.page_count(),
        )
    }

    fn turn(&mut self, dir: CycleDir, ctx: &mut Ctx<PagedOutput<T::Output>>) {
        let last = self.page_count().saturating_sub(1);
        let target = match dir {
            CycleDir::Next => (self.page + 1).min(last),
            CycleDir::Previous => self.page.saturating_sub(1),
        };
        if target == self.page {
            return;
        }
        self.page = target;
        self.sync_controls();
        ctx.emit(PagedOutput::Page(self.page));
        ctx.request_paint(UpdateMode::Gui);
        ctx.mark_layout_dirty();
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(page = self.page)))]
    async fn on_previous(&mut self, _: Tapped, ctx: &mut Ctx<PagedOutput<T::Output>>) {
        self.turn(CycleDir::Previous, ctx);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(index = index)))]
    async fn on_item(
        &mut self,
        index: usize,
        output: T::Output,
        ctx: &mut Ctx<PagedOutput<T::Output>>,
    ) {
        ctx.emit(PagedOutput::Item(index, output));
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(page = self.page)))]
    async fn on_next(&mut self, _: Tapped, ctx: &mut Ctx<PagedOutput<T::Output>>) {
        self.turn(CycleDir::Next, ctx);
    }

    fn measure_pages(&mut self) {
        let available = self.form.available(&self.rect);
        let visible = self.visible();
        let controls = self.controls_shown();
        let mut measured = self.measured.take().unwrap_or_else(|| Measured {
            item_lengths: vec![0; self.items.len()],
            control_width: 0,
            pages: Vec::new(),
        });
        for index in visible {
            let node = &self.items[index] as &dyn AnyComponent;
            measured.item_lengths[index] = match self.form {
                Form::Row => width_of(node),
                Form::FullPage => height_of(node),
            };
        }
        if self.form == Form::Row && controls {
            measured.control_width = width_of(&self.previous);
        }
        let reserve = match self.form {
            Form::Row => 2 * (measured.control_width + self.gap),
            Form::FullPage => self.footer.metrics.height + self.gap,
        };
        measured.pages = split_lengths(&measured.item_lengths, available, self.gap, reserve);
        self.page = self.page.min(measured.pages.len().saturating_sub(1));
        self.measured = Some(measured);
        self.sync_controls();
    }
}

fn width_of(node: &dyn AnyComponent) -> i32 {
    node.rect().width() as i32
}

fn height_of(node: &dyn AnyComponent) -> i32 {
    node.rect().height() as i32
}

fn footer_side<'a>(child: Node<'a>, justify_content: JustifyContent, edge: f32) -> Node<'a> {
    Stack::row([child])
        .with_style(Style {
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            flex_shrink: 0.0,
            align_items: AlignItems::CENTER,
            justify_content,
            padding: Rect {
                left: LengthPercentage::length(edge),
                right: LengthPercentage::length(edge),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..Style::default()
        })
        .into()
}

/// The items of a full page with a footer, as a column that takes the height the
/// footer leaves.
///
/// The column does not grow with its content, so an item longer than a page
/// keeps its length and overflows it while the footer stays at the bottom of the
/// container. `container` is the style of the container, whose alignment and gap
/// the column continues.
fn item_column<'a>(items: impl Iterator<Item = Node<'a>>, container: Style) -> Node<'a> {
    Stack::column(items)
        .with_style(Style {
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            min_size: Size {
                width: LengthPercentageAuto::auto(),
                height: LengthPercentageAuto::length(0.0),
            },
            align_items: container.align_items,
            gap: container.gap,
            ..Style::default()
        })
        .into()
}

/// Splits lengths along one axis into pages that fit `available` pixels.
///
/// Everything on one page when it fits without reserve. Otherwise every page
/// fits with `reserve` pixels taken off the available length, and holds at least
/// one item so an item longer than a page gets a page of its own.
fn split_lengths(lengths: &[i32], available: i32, gap: i32, reserve: i32) -> Vec<Range<usize>> {
    if lengths.is_empty() {
        return Vec::new();
    }
    let total = lengths.iter().sum::<i32>() + gap * (lengths.len() as i32 - 1);
    if total <= available {
        return std::iter::once(0..lengths.len()).collect();
    }
    let capacity = available - reserve;
    let mut pages = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (index, length) in lengths.iter().enumerate() {
        let needed = if index == start {
            *length
        } else {
            used + gap + length
        };
        if index > start && needed > capacity {
            pages.push(start..index);
            start = index;
            used = *length;
        } else {
            used = needed;
        }
    }
    pages.push(start..lengths.len());
    pages
}

impl<T: Children + 'static> Component for Paged<T> {
    type Output = PagedOutput<T::Output>;

    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<Self::Output>) -> bool {
        match evt {
            Event::Gesture(GestureEvent::Swipe { dir, .. }) if self.form.takes_swipes() => {
                match dir {
                    Dir::West => {
                        self.turn(CycleDir::Next, ctx);
                        true
                    }
                    Dir::East => {
                        self.turn(CycleDir::Previous, ctx);
                        true
                    }
                    _ => false,
                }
            }
            Event::Device(DeviceEvent::Button { code, status, .. })
                if self.form.takes_buttons() =>
            {
                match code {
                    ButtonCode::Forward | ButtonCode::Backward => {
                        if *status == ButtonStatus::Pressed && !self.paused {
                            let dir = if *code == ButtonCode::Forward {
                                CycleDir::Next
                            } else {
                                CycleDir::Previous
                            };
                            self.turn(dir, ctx);
                        }
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn layout(&self) -> Node<'_> {
        let visible = self.visible();
        let controls = self.controls_shown();
        let items = (0..self.items.len()).map(|index| {
            if visible.contains(&index) {
                node(&self.items[index])
            } else {
                hidden(&self.items[index])
            }
        });
        match self.form {
            Form::Row => Node::group(
                std::iter::once(if controls {
                    node(&self.previous)
                } else {
                    hidden(&self.previous)
                })
                .chain(items)
                .chain(std::iter::once(if controls {
                    node(&self.next)
                } else {
                    hidden(&self.next)
                }))
                .chain([
                    hidden(&self.position),
                    hidden(&self.footer),
                    hidden(&self.footer_previous),
                ]),
            ),
            Form::FullPage if controls => {
                let edge = self.footer.metrics.edge;
                let footer = Node::wrap(
                    &self.footer,
                    Node::group([
                        footer_side(
                            node(&self.footer_previous),
                            JustifyContent::FLEX_START,
                            edge,
                        ),
                        node(&self.position),
                        footer_side(node(&self.next), JustifyContent::FLEX_END, edge),
                    ]),
                );
                Node::group([
                    item_column(items, Component::style(self)),
                    footer,
                    hidden(&self.previous),
                ])
            }
            Form::FullPage => Node::group(items.chain([
                hidden(&self.previous),
                hidden(&self.footer),
                hidden(&self.footer_previous),
                hidden(&self.position),
                hidden(&self.next),
            ])),
        }
    }

    fn render(&self, context: &mut AppContext) {
        let (fb, _) = context.framebuffer_with_dpi();
        fb.draw_rectangle(&self.rect, WHITE);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        let mut style = self.style.clone();
        style.display = Display::Flex;
        style.flex_direction = self.form.direction();
        style.gap = match self.form {
            Form::Row => Size {
                width: LengthPercentage::length(self.gap as f32),
                height: LengthPercentage::length(0.0),
            },
            Form::FullPage => Size {
                width: LengthPercentage::length(0.0),
                height: LengthPercentage::length(self.gap as f32),
            },
        };
        if style.align_items == AlignItems::NORMAL {
            style.align_items = match self.form {
                Form::Row => AlignItems::CENTER,
                Form::FullPage => AlignItems::STRETCH,
            };
        }
        if style.justify_content == JustifyContent::NORMAL {
            style.justify_content = match self.form {
                Form::Row => JustifyContent::CENTER,
                Form::FullPage => JustifyContent::FLEX_START,
            };
        }
        if self.form == Form::FullPage && style.min_size.height == LengthPercentageAuto::auto() {
            style.min_size.height = LengthPercentageAuto::length(0.0);
        }
        style
    }

    fn laid_out(&mut self, context: &mut AppContext) -> bool {
        let mut changed = false;
        if self.form == Form::FullPage {
            let metrics = FooterMetrics::new(context.device.dpi());
            if self.footer.metrics != metrics {
                self.footer.metrics = metrics;
                self.footer_previous = Button::new(Content::Text(fl!("paged-previous")))
                    .with_style(metrics.button_style());
                self.next = Button::new(Content::Text(fl!("paged-next")))
                    .with_style(metrics.button_style());
                self.sync_controls();
                changed = true;
            }
        }
        if self.widths_stale {
            self.widths_stale = false;
            return true;
        }
        let before = self.layout_state();
        self.measure_pages();
        let after = self.layout_state();
        changed
            || match self.form {
                Form::Row => before.0 != after.0 || before.1 != after.1,
                Form::FullPage => before != after,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::context::test_helpers::create_test_context;
    use crate::device::{DeviceHardware as _, DeviceIdentity};
    use crate::fl;
    use crate::geom::{Point, Rectangle};
    use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
    use crate::unit::scale_by_dpi;
    use crate::view::SMALL_BAR_HEIGHT;
    use crate::view::component::layout::Layout;
    use crate::view::component::{KOBO_SCREENS, Paint, dispatch, render_tree};
    use taffy::Dimension;

    const CHIP_WIDTH: f32 = 120.0;
    const CHIP_HEIGHT: f32 = 20.0;
    const GAP: i32 = 10;
    const LIST_HEIGHT: i32 = 100;

    fn split(widths: &[i32], available: i32, control: i32, gap: i32) -> Vec<Range<usize>> {
        split_lengths(widths, available, gap, 2 * (control + gap))
    }

    #[derive(Component)]
    struct Chip {
        #[rect]
        rect: LaidOut,
        id: usize,
    }

    impl Component for Chip {
        type Output = usize;

        async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<usize>) -> bool {
            match evt {
                Event::Gesture(GestureEvent::Tap(_)) => {
                    ctx.emit(self.id);
                    true
                }
                _ => false,
            }
        }

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::length(CHIP_WIDTH),
                    height: Dimension::length(CHIP_HEIGHT),
                },
                flex_shrink: 0.0,
                ..Style::default()
            }
        }
    }

    fn chips(count: usize) -> Paged<Chip> {
        Paged::new(
            (0..count)
                .map(|id| Chip {
                    rect: LaidOut::default(),
                    id,
                })
                .collect(),
        )
        .with_gap(GAP)
    }

    fn area(width: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, LIST_HEIGHT))
    }

    fn relayout(paged: &mut Paged<Chip>, width: i32, context: &mut AppContext) {
        Layout::new()
            .compute(paged, area(width), context)
            .expect("layout succeeds");
    }

    fn child_rects(paged: &Paged<Chip>) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        <Paged<Chip> as AnyComponent>::for_each_child_ref(paged, &mut |child| {
            if !child.is_hidden() {
                rects.push(*child.rect());
            }
        });
        rects
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn tap(point: Point) -> Event {
        Event::Gesture(GestureEvent::Tap(point))
    }

    fn swipe(dir: Dir, start: Point) -> Event {
        Event::Gesture(GestureEvent::Swipe {
            dir,
            start,
            end: start,
        })
    }

    #[tokio::test]
    async fn controls_are_shown_only_when_there_is_more_than_one_page() {
        let mut context = create_test_context().await;
        for width in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [w, h]) {
            let mut single = chips(1);
            relayout(&mut single, width, &mut context);
            assert_eq!(single.page_count(), 1, "one chip at width {width}");
            assert!(
                !single.controls_shown(),
                "no controls on one page at width {width}"
            );

            let mut many = chips(20);
            relayout(&mut many, width, &mut context);
            assert!(
                many.page_count() > 1,
                "20 chips span pages at width {width}"
            );
            assert!(
                many.controls_shown(),
                "controls on many pages at width {width}"
            );
        }
    }

    #[test]
    fn split_keeps_everything_on_one_page_when_it_fits() {
        assert_eq!(split(&[], 100, 10, 5), Vec::<Range<usize>>::new());
        assert_eq!(split(&[40, 40], 85, 10, 5), vec![0..2]);
        assert_eq!(split(&[200], 100, 10, 5), vec![0..1]);
    }

    #[test]
    fn split_fits_every_page_between_the_controls() {
        let widths = [40; 7];
        let pages = split(&widths, 120, 10, 5);
        let capacity = 120 - 2 * (10 + 5);

        assert_eq!(pages, vec![0..2, 2..4, 4..6, 6..7]);
        for page in &pages {
            let used = widths[page.clone()].iter().sum::<i32>() + 5 * (page.len() as i32 - 1);
            assert!(used <= capacity, "page {page:?} uses {used} of {capacity}");
        }
    }

    #[test]
    fn split_gives_an_item_wider_than_a_page_a_page_of_its_own() {
        assert_eq!(split(&[30, 500, 30], 120, 10, 5), vec![0..1, 1..2, 2..3]);
    }

    #[tokio::test]
    async fn every_item_is_reachable_inside_the_list_at_every_resolution() {
        let mut context = create_test_context().await;
        for width in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [w, h]) {
            for count in [1, 5, 20] {
                let mut paged = chips(count);
                relayout(&mut paged, width, &mut context);
                let bounds = area(width);
                let mut seen = Vec::new();

                loop {
                    let rects = child_rects(&paged);
                    let multiple = paged.page_count() > 1;
                    let visible = paged.visible_items();
                    assert_eq!(
                        rects.len(),
                        visible.len() + if multiple { 2 } else { 0 },
                        "{count} chips at {width}: controls only with more than one page"
                    );
                    for (index, rect) in rects.iter().enumerate() {
                        assert!(
                            bounds.contains(rect),
                            "{count} chips at {width}: {rect:?} leaves {bounds:?}"
                        );
                        for other in &rects[index + 1..] {
                            assert!(
                                !rect.overlaps(other),
                                "{count} chips at {width}: {rect:?} overlaps {other:?}"
                            );
                        }
                    }
                    seen.extend(visible.iter().map(|chip| chip.id));

                    if paged.page() + 1 >= paged.page_count() {
                        break;
                    }
                    let mut ctx = Ctx::new();
                    let start = center(&bounds);
                    assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
                    relayout(&mut paged, width, &mut context);
                }

                assert_eq!(
                    seen,
                    (0..count).collect::<Vec<_>>(),
                    "{count} chips at {width}"
                );
                if count == 1 {
                    assert_eq!(paged.page_count(), 1);
                }
                if count == 20 {
                    assert!(paged.page_count() > 1, "20 chips fit at {width}");
                }
            }
        }
    }

    #[tokio::test]
    async fn layout_settles_after_the_split() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let settled = child_rects(&paged);

        assert!(!Component::laid_out(&mut paged, &mut context));
        relayout(&mut paged, 600, &mut context);

        assert_eq!(child_rects(&paged), settled);
    }

    #[tokio::test]
    async fn tapping_the_next_control_turns_the_page() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let next = *AnyComponent::rect(&paged.next);

        let mut ctx = Ctx::new();
        let handled = dispatch(&mut paged, &tap(center(&next)), &mut ctx).await;

        assert!(handled);
        assert_eq!(paged.page(), 1);
        assert_eq!(ctx.outputs, vec![PagedOutput::Page(1)]);
        assert!(ctx.pass.layout_dirty);
        assert!(ctx.pass.paints.contains(&Paint {
            rect: *paged.rect,
            mode: UpdateMode::Gui,
            wait: true,
        }));
    }

    #[tokio::test]
    async fn tapping_a_control_at_either_end_keeps_the_page() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let previous = *AnyComponent::rect(&paged.previous);

        let mut ctx = Ctx::new();
        let handled = dispatch(&mut paged, &tap(center(&previous)), &mut ctx).await;

        assert!(handled);
        assert_eq!(paged.page(), 0);
        assert!(!ctx.pass.layout_dirty);
        assert!(ctx.pass.paints.is_empty());
    }

    #[tokio::test]
    async fn the_controls_keep_their_place_on_every_page() {
        let mut context = create_test_context().await;
        for width in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [w, h]) {
            let mut paged = chips(20);
            relayout(&mut paged, width, &mut context);
            let previous = *AnyComponent::rect(&paged.previous);
            let next = *AnyComponent::rect(&paged.next);
            assert_eq!((previous.min.x, next.max.x), (0, width));

            while paged.page() + 1 < paged.page_count() {
                dispatch(&mut paged, &tap(center(&next)), &mut Ctx::new()).await;
                relayout(&mut paged, width, &mut context);
                assert_eq!(*AnyComponent::rect(&paged.previous), previous);
                assert_eq!(*AnyComponent::rect(&paged.next), next);
            }
        }
    }

    #[tokio::test]
    async fn swiping_west_and_east_turns_the_page_and_stops_at_the_ends() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let start = center(&area(600));

        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::East, start), &mut ctx).await);
        assert_eq!(paged.page(), 0);
        assert!(!ctx.pass.layout_dirty);
        assert!(ctx.outputs.is_empty());

        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
        assert_eq!(paged.page(), 1);
        assert!(ctx.pass.layout_dirty);

        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::East, start), &mut ctx).await);
        assert_eq!(paged.page(), 0);

        while paged.page() + 1 < paged.page_count() {
            let mut ctx = Ctx::new();
            assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
            relayout(&mut paged, 600, &mut context);
        }
        let last = paged.page();
        assert!(last > 0);
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
        assert_eq!(paged.page(), last);
        assert!(ctx.outputs.is_empty());

        let mut ctx = Ctx::new();
        assert!(!dispatch(&mut paged, &swipe(Dir::North, start), &mut ctx).await);
    }

    #[tokio::test]
    async fn swiping_outside_the_list_is_ignored() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);

        let mut ctx = Ctx::new();
        let handled = dispatch(
            &mut paged,
            &swipe(Dir::West, Point::new(300, LIST_HEIGHT + 50)),
            &mut ctx,
        )
        .await;

        assert!(!handled);
        assert_eq!(paged.page(), 0);
    }

    #[tokio::test]
    async fn an_item_output_reaches_the_owner_with_its_index() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let start = center(&area(600));
        let mut turn = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut turn).await);
        relayout(&mut paged, 600, &mut context);
        assert_eq!(paged.page(), 1);

        let expected = paged.visible_items()[0].id;
        assert!(expected > 0, "the second page starts after the first");
        let item = *AnyComponent::rect(&paged.items[expected]);
        let mut ctx = Ctx::new();
        let handled = dispatch(&mut paged, &tap(center(&item)), &mut ctx).await;

        assert!(handled);
        assert_eq!(ctx.outputs, vec![PagedOutput::Item(expected, expected)]);
    }

    #[tokio::test]
    async fn replacing_the_items_clamps_the_page() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let start = center(&area(600));
        while paged.page() + 1 < paged.page_count() {
            let mut ctx = Ctx::new();
            dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await;
            relayout(&mut paged, 600, &mut context);
        }
        assert!(paged.page() > 1);

        paged.set_items(chips(5).items);
        assert!(paged.page() < 5);
        relayout(&mut paged, 600, &mut context);
        assert!(paged.page() < paged.page_count());

        paged.set_items(chips(1).items);
        relayout(&mut paged, 600, &mut context);
        assert_eq!((paged.page(), paged.page_count()), (0, 1));
    }

    #[tokio::test]
    async fn replacing_the_items_keeps_a_page_that_is_still_in_range() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);
        let start = center(&area(600));
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
        relayout(&mut paged, 600, &mut context);
        assert_eq!(paged.page(), 1);

        paged.set_items(chips(20).items);
        assert_eq!(paged.page(), 1);
        relayout(&mut paged, 600, &mut context);
        assert_eq!(paged.page(), 1);
    }

    #[tokio::test]
    async fn repaging_wide_narrow_wide_keeps_every_item() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);

        async fn collect(
            paged: &mut Paged<Chip>,
            width: i32,
            context: &mut AppContext,
        ) -> Vec<Vec<usize>> {
            let bounds = area(width);
            relayout(paged, width, context);
            let mut pages = Vec::new();
            loop {
                for rect in child_rects(paged) {
                    assert!(bounds.contains(&rect), "{rect:?} leaves {bounds:?}");
                }
                pages.push(paged.visible_items().iter().map(|chip| chip.id).collect());
                if paged.page() + 1 >= paged.page_count() {
                    break;
                }
                let mut ctx = Ctx::new();
                let start = center(&bounds);
                assert!(dispatch(paged, &swipe(Dir::West, start), &mut ctx).await);
                relayout(paged, width, context);
            }
            while paged.page() > 0 {
                let mut ctx = Ctx::new();
                let start = center(&bounds);
                assert!(dispatch(paged, &swipe(Dir::East, start), &mut ctx).await);
                relayout(paged, width, context);
            }
            pages
        }

        let wide = collect(&mut paged, 600, &mut context).await;
        let narrow = collect(&mut paged, 300, &mut context).await;
        let again = collect(&mut paged, 600, &mut context).await;

        assert_eq!(again, wide);
        assert!(narrow.len() > wide.len(), "narrow width makes more pages");
        assert!(narrow.iter().all(|page| !page.is_empty()));
        let mut seen = wide.iter().flatten().copied().collect::<Vec<_>>();
        seen.sort_unstable();
        assert_eq!(seen, (0..20).collect::<Vec<_>>());
        assert_eq!(narrow.iter().flatten().count(), 20);
    }

    const FULL_HEIGHT: f32 = 60.0;

    #[derive(Component)]
    struct FullChip {
        #[rect]
        rect: LaidOut,
        id: usize,
        height: f32,
        ink: Color,
    }

    impl Component for FullChip {
        type Output = usize;

        async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<usize>) -> bool {
            match evt {
                Event::Gesture(GestureEvent::Tap(_)) => {
                    ctx.emit(self.id);
                    true
                }
                _ => false,
            }
        }

        fn render(&self, context: &mut AppContext) {
            let (fb, _) = context.framebuffer_with_dpi();
            fb.draw_rectangle(&self.rect, self.ink);
        }

        fn opaque(&self) -> bool {
            true
        }

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::auto(),
                    height: Dimension::length(self.height),
                },
                flex_shrink: 0.0,
                ..Style::default()
            }
        }
    }

    fn full_chip(id: usize, height: f32) -> FullChip {
        FullChip {
            rect: LaidOut::default(),
            id,
            height,
            ink: BLACK,
        }
    }

    fn pixels(context: &AppContext, area: &Rectangle) -> Vec<Color> {
        let fb = context.device.framebuffer();
        (area.min.y..area.max.y)
            .flat_map(|y| (area.min.x..area.max.x).map(move |x| fb.get_pixel(x as u32, y as u32)))
            .collect()
    }

    fn full_list(items: Vec<FullChip>) -> Paged<FullChip> {
        Paged::full_page(items).with_gap(GAP)
    }

    fn full_items(count: usize) -> Paged<FullChip> {
        full_list((0..count).map(|id| full_chip(id, FULL_HEIGHT)).collect())
    }

    fn full_area(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn relayout_full(
        paged: &mut Paged<FullChip>,
        width: i32,
        height: i32,
        context: &mut AppContext,
    ) {
        Layout::new()
            .compute(paged, full_area(width, height), context)
            .expect("layout succeeds");
    }

    fn physical(code: ButtonCode, status: ButtonStatus) -> Event {
        Event::Device(DeviceEvent::Button {
            time: 0.0,
            code,
            status,
        })
    }

    async fn collect_full(
        paged: &mut Paged<FullChip>,
        width: i32,
        height: i32,
        context: &mut AppContext,
    ) -> Vec<Vec<usize>> {
        relayout_full(paged, width, height, context);
        while paged.page() > 0 {
            let mut ctx = Ctx::new();
            assert!(
                dispatch(
                    paged,
                    &physical(ButtonCode::Backward, ButtonStatus::Pressed),
                    &mut ctx,
                )
                .await
            );
            relayout_full(paged, width, height, context);
        }
        let mut pages: Vec<Vec<usize>> = Vec::new();
        loop {
            for index in paged.visible() {
                let rect = *AnyComponent::rect(&paged.items[index]);
                assert_eq!(
                    rect.height() as i32,
                    FULL_HEIGHT as i32,
                    "row {index} keeps its height at {width}x{height}"
                );
            }
            pages.push(paged.visible_items().iter().map(|chip| chip.id).collect());
            if paged.page() + 1 >= paged.page_count() {
                break;
            }
            let mut ctx = Ctx::new();
            assert!(
                dispatch(
                    paged,
                    &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                    &mut ctx,
                )
                .await
            );
            relayout_full(paged, width, height, context);
        }
        pages
    }

    const BAR_HEIGHT: f32 = 100.0;

    #[derive(Component)]
    struct FixedBar {
        #[rect]
        rect: LaidOut,
    }

    impl Component for FixedBar {
        type Output = std::convert::Infallible;

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::length(BAR_HEIGHT),
                },
                flex_shrink: 0.0,
                ..Style::default()
            }
        }
    }

    #[derive(Component)]
    struct FullPageParent {
        #[rect]
        rect: LaidOut,
        #[child]
        bar: FixedBar,
        #[child(on = Self::on_paged)]
        paged: Paged<FullChip>,
    }

    impl FullPageParent {
        async fn on_paged(&mut self, _: PagedOutput<usize>, _: &mut Ctx<std::convert::Infallible>) {
        }
    }

    impl Component for FullPageParent {
        type Output = std::convert::Infallible;

        fn style(&self) -> Style {
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::STRETCH,
                ..Style::default()
            }
        }
    }

    #[tokio::test]
    async fn full_page_shrinks_inside_a_growing_column_parent() {
        let mut context = create_test_context().await;
        let bounds = full_area(600, 800);
        let mut parent = FullPageParent {
            rect: LaidOut::default(),
            bar: FixedBar {
                rect: LaidOut::default(),
            },
            paged: full_items(40).with_style(Style {
                flex_grow: 1.0,
                flex_basis: Dimension::length(0.0),
                ..Style::default()
            }),
        };

        Layout::new()
            .compute(&mut parent, bounds, &mut context)
            .expect("layout succeeds");

        let paged_rect = *AnyComponent::rect(&parent.paged);
        assert_eq!(paged_rect.min.y, BAR_HEIGHT as i32);
        assert_eq!(
            paged_rect.max.y, bounds.max.y,
            "the growing container ends at the parent's bottom"
        );
        assert!(parent.paged.page_count() > 1, "40 rows span pages");
        assert!(parent.paged.controls_shown());
        let footer_height = scale_by_dpi(SMALL_BAR_HEIGHT, context.device.dpi()) as i32;
        let footer_band = Rectangle::new(
            Point::new(0, bounds.max.y - footer_height),
            Point::new(bounds.max.x, bounds.max.y),
        );
        for rect in [
            *AnyComponent::rect(&parent.paged.footer_previous),
            *AnyComponent::rect(&parent.paged.position),
            *AnyComponent::rect(&parent.paged.next),
        ] {
            assert!(bounds.contains(&rect), "{rect:?} leaves {bounds:?}");
            assert!(
                footer_band.contains(&rect),
                "footer control {rect:?} leaves {footer_band:?}"
            );
        }
    }

    #[tokio::test]
    async fn full_page_splits_whole_items_in_order_without_overlapping_the_footer() {
        let mut context = create_test_context().await;
        let dpi = context.device.dpi();
        let footer_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let padding = scale_by_dpi(32.0, dpi) as i32;
        let edge = scale_by_dpi(24.0, dpi) as i32;
        for (w, h) in KOBO_SCREENS {
            for (width, height) in [(w, h), (h, w)] {
                for count in [1, 5, 40] {
                    let mut paged = full_items(count);
                    relayout_full(&mut paged, width, height, &mut context);
                    let bounds = full_area(width, height);
                    let footer_band = Rectangle::new(
                        Point::new(0, height - footer_height),
                        Point::new(width, height),
                    );
                    let mut seen = Vec::new();
                    loop {
                        let multiple = paged.page_count() > 1;
                        let range = paged.visible();
                        let visible = paged.visible_items();
                        assert_eq!(range.len(), visible.len());
                        assert!(
                            !visible.is_empty(),
                            "{count} rows at {width}x{height} have an empty page"
                        );
                        let mut item_rects = Vec::new();
                        for index in range.clone() {
                            let rect = *AnyComponent::rect(&paged.items[index]);
                            assert_eq!(
                                rect.width() as i32,
                                width,
                                "row {index} at {width}x{height}"
                            );
                            assert_eq!(
                                rect.height() as i32,
                                FULL_HEIGHT as i32,
                                "row {index} height at {width}x{height}"
                            );
                            assert!(
                                bounds.contains(&rect),
                                "{count} rows at {width}x{height}: {rect:?} leaves {bounds:?}"
                            );
                            if multiple {
                                assert!(
                                    !rect.overlaps(&footer_band),
                                    "{count} rows at {width}x{height}: {rect:?} overlaps {footer_band:?}"
                                );
                            }
                            for other in &item_rects {
                                assert!(
                                    !rect.overlaps(other),
                                    "{count} rows at {width}x{height}: {rect:?} overlaps {other:?}"
                                );
                            }
                            item_rects.push(rect);
                        }
                        seen.extend(range);
                        assert_eq!(paged.controls_shown(), multiple);
                        if multiple {
                            let previous = *AnyComponent::rect(&paged.footer_previous);
                            let position = *AnyComponent::rect(&paged.position);
                            let next = *AnyComponent::rect(&paged.next);
                            for rect in [previous, position, next] {
                                assert!(
                                    footer_band.contains(&rect),
                                    "{count} rows at {width}x{height}: {rect:?} leaves {footer_band:?}"
                                );
                            }
                            assert_eq!(
                                previous.min.x, edge,
                                "{count} rows at {width}x{height}: previous edge"
                            );
                            assert_eq!(
                                next.max.x,
                                width - edge,
                                "{count} rows at {width}x{height}: next edge"
                            );
                            assert_eq!(
                                previous.height() as i32,
                                footer_height - padding,
                                "{count} rows at {width}x{height}: previous height"
                            );
                            assert_eq!(
                                next.height() as i32,
                                footer_height - padding,
                                "{count} rows at {width}x{height}: next height"
                            );
                            let center = center(&position);
                            assert!(
                                (center.x - width / 2).abs() <= 1,
                                "{count} rows at {width}x{height}: position {position:?} is not centred"
                            );
                            let mut button_label = None;
                            <Button as AnyComponent>::for_each_child_ref(
                                &paged.footer_previous,
                                &mut |child| {
                                    if !child.is_hidden() {
                                        button_label = Some(*child.rect());
                                    }
                                },
                            );
                            let button_label =
                                button_label.expect("the previous button has a label");
                            assert_eq!(
                                previous.width() as i32 - button_label.width() as i32,
                                2 * padding,
                                "{count} rows at {width}x{height}: button padding"
                            );
                            let page = paged.page() + 1;
                            let pages = paged.page_count();
                            assert_eq!(
                                paged.position.text(),
                                fl!("paged-position", page = page, pages = pages)
                            );
                        } else {
                            let mut shown = 0;
                            <Paged<FullChip> as AnyComponent>::for_each_child_ref(
                                &paged,
                                &mut |child| {
                                    if !child.is_hidden() {
                                        shown += 1;
                                    }
                                },
                            );
                            assert_eq!(
                                shown,
                                visible.len(),
                                "{count} rows at {width}x{height}: footer shown on one page"
                            );
                        }
                        if paged.page() + 1 >= paged.page_count() {
                            break;
                        }
                        let mut ctx = Ctx::new();
                        assert!(
                            dispatch(
                                &mut paged,
                                &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                                &mut ctx,
                            )
                            .await
                        );
                        relayout_full(&mut paged, width, height, &mut context);
                    }
                    assert_eq!(
                        seen,
                        (0..count).collect::<Vec<_>>(),
                        "{count} rows at {width}x{height}"
                    );
                    if count == 1 {
                        assert_eq!(paged.page_count(), 1);
                        assert!(!paged.controls_shown());
                    }
                    if count == 40 {
                        assert!(paged.page_count() > 1, "40 rows fit at {width}x{height}");
                        assert!(paged.controls_shown());
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn full_page_edges() {
        let mut context = create_test_context().await;

        let mut empty = full_list(Vec::new());
        relayout_full(&mut empty, 600, 800, &mut context);
        assert_eq!(
            (
                empty.page_count(),
                empty.visible_items().len(),
                empty.controls_shown()
            ),
            (0, 0, false)
        );

        let mut exact = full_items(4);
        let exact_height = 4 * FULL_HEIGHT as i32 + 3 * GAP;
        relayout_full(&mut exact, 400, exact_height, &mut context);
        assert_eq!(exact.page_count(), 1);
        assert!(!exact.controls_shown());
        assert_eq!(exact.visible_items().len(), 4);
        let last = *AnyComponent::rect(&exact.items[3]);
        assert_eq!(last.max.y, exact_height);

        let mut tall = full_list(vec![
            full_chip(0, FULL_HEIGHT),
            full_chip(1, 500.0),
            full_chip(2, FULL_HEIGHT),
        ]);
        relayout_full(&mut tall, 600, 300, &mut context);
        assert_eq!(tall.page_count(), 3);
        assert_eq!(tall.visible_items().len(), 1);
        assert_eq!(tall.visible_items()[0].id, 0);
        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut tall,
                &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        relayout_full(&mut tall, 600, 300, &mut context);
        assert_eq!(tall.page_count(), 3);
        assert_eq!(tall.visible_items()[0].id, 1);
        for _ in 0..3 {
            relayout_full(&mut tall, 600, 300, &mut context);
            assert_eq!(tall.page_count(), 3);
            assert_eq!(tall.visible_items()[0].id, 1);
        }

        let bounds = full_area(600, 300);
        let footer_top = 300 - scale_by_dpi(SMALL_BAR_HEIGHT, context.device.dpi()) as i32;
        let band = Rectangle::new(Point::new(0, footer_top), bounds.max);
        let item = *AnyComponent::rect(&tall.items[1]);
        assert_eq!(item.height(), 500);
        let previous = *AnyComponent::rect(&tall.footer_previous);
        let position = *AnyComponent::rect(&tall.position);
        let next = *AnyComponent::rect(&tall.next);
        for control in [previous, position, next] {
            assert!(band.contains(&control), "{control:?} leaves {band:?}");
            assert!(item.contains(&control), "{item:?} lies under {control:?}");
        }

        tall.items_mut()[1].ink = WHITE;
        render_tree(&tall, &mut context, &bounds);
        let footer_alone = pixels(&context, &band);
        tall.items_mut()[1].ink = BLACK;
        for clip in [bounds, item] {
            render_tree(&tall, &mut context, &clip);
            assert_eq!(
                pixels(&context, &band),
                footer_alone,
                "the item shows in the footer after a repaint of {clip:?}"
            );
            let fb = context.device.framebuffer();
            assert_eq!(fb.get_pixel(0, footer_top as u32 - 1), BLACK);
            assert_eq!(fb.get_pixel(0, footer_top as u32), BLACK);
            assert_eq!(fb.get_pixel(0, 299), WHITE);
        }

        for (point, outputs) in [
            (Point::new(1, footer_top - 1), vec![PagedOutput::Item(1, 1)]),
            (Point::new(1, 299), Vec::new()),
            (center(&position), Vec::new()),
        ] {
            let mut ctx = Ctx::new();
            dispatch(&mut tall, &tap(point), &mut ctx).await;
            assert_eq!(ctx.outputs, outputs, "tap at {point:?}");
        }

        for (control, page, way_back) in [
            (next, 2, ButtonCode::Backward),
            (previous, 0, ButtonCode::Forward),
        ] {
            let mut ctx = Ctx::new();
            assert!(dispatch(&mut tall, &tap(center(&control)), &mut ctx).await);
            assert_eq!(ctx.outputs, vec![PagedOutput::Page(page)]);
            relayout_full(&mut tall, 600, 300, &mut context);
            assert_eq!(tall.visible_items()[0].id, page);
            let back = physical(way_back, ButtonStatus::Pressed);
            assert!(dispatch(&mut tall, &back, &mut Ctx::new()).await);
            relayout_full(&mut tall, 600, 300, &mut context);
            assert_eq!(tall.page(), 1);
        }
    }

    #[tokio::test]
    async fn full_page_rotation_resplits_and_clamps_the_page() {
        let mut context = create_test_context().await;
        let mut paged = full_items(20);
        relayout_full(&mut paged, 800, 600, &mut context);
        let original = collect_full(&mut paged, 800, 600, &mut context).await;
        let pages_before = paged.page_count();
        assert!(pages_before > 2, "20 rows span pages at 800x600");
        assert_eq!(paged.page(), pages_before - 1);

        relayout_full(&mut paged, 600, 800, &mut context);
        let pages_after = paged.page_count();
        assert!(
            pages_after < pages_before,
            "rotation makes fewer pages: {pages_after} vs {pages_before}"
        );
        assert_eq!(paged.page(), pages_after - 1, "clamped to the last page");
        let rotated = collect_full(&mut paged, 600, 800, &mut context).await;
        assert_eq!(rotated.len(), pages_after);
        assert_eq!(
            rotated.iter().flatten().copied().collect::<Vec<_>>(),
            (0..20).collect::<Vec<_>>()
        );
        let again = collect_full(&mut paged, 800, 600, &mut context).await;
        assert_eq!(again, original);
    }

    #[tokio::test]
    async fn full_page_physical_buttons_turn_only_on_press() {
        let mut context = create_test_context().await;
        let mut paged = full_items(20);
        relayout_full(&mut paged, 600, 800, &mut context);
        assert!(paged.page_count() > 1);

        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Backward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 0);
        assert!(ctx.outputs.is_empty());
        assert!(!ctx.pass.layout_dirty);

        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 1);
        assert_eq!(ctx.outputs, vec![PagedOutput::Page(1)]);
        assert!(ctx.pass.layout_dirty);
        assert!(ctx.pass.paints.contains(&Paint {
            rect: *paged.rect,
            mode: UpdateMode::Gui,
            wait: true,
        }));
        relayout_full(&mut paged, 600, 800, &mut context);

        for (code, status) in [
            (ButtonCode::Forward, ButtonStatus::Released),
            (ButtonCode::Forward, ButtonStatus::Repeated),
            (ButtonCode::Backward, ButtonStatus::Released),
            (ButtonCode::Backward, ButtonStatus::Repeated),
        ] {
            let before = paged.page();
            let mut ctx = Ctx::new();
            assert!(
                dispatch(&mut paged, &physical(code, status), &mut ctx).await,
                "{code:?} {status:?} is consumed"
            );
            assert_eq!(paged.page(), before, "{code:?} {status:?}");
            assert!(ctx.outputs.is_empty());
            assert!(!ctx.pass.layout_dirty);
        }

        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Backward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 0);
        assert_eq!(ctx.outputs, vec![PagedOutput::Page(0)]);

        while paged.page() + 1 < paged.page_count() {
            let mut ctx = Ctx::new();
            assert!(
                dispatch(
                    &mut paged,
                    &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                    &mut ctx,
                )
                .await
            );
            relayout_full(&mut paged, 600, 800, &mut context);
        }
        let last = paged.page();
        assert!(last > 0);
        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), last);
        assert!(ctx.outputs.is_empty());
        assert!(!ctx.pass.layout_dirty);
    }

    #[tokio::test]
    async fn paused_full_page_ignores_buttons_but_not_taps() {
        let mut context = create_test_context().await;
        let mut paged = full_items(20);
        relayout_full(&mut paged, 600, 800, &mut context);
        paged.set_paused(true);

        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Forward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 0);
        assert!(ctx.outputs.is_empty());

        let next = *AnyComponent::rect(&paged.next);
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &tap(center(&next)), &mut ctx).await);
        assert_eq!(paged.page(), 1);
        assert_eq!(ctx.outputs, vec![PagedOutput::Page(1)]);

        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Backward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 1);
        assert!(ctx.outputs.is_empty());

        paged.set_paused(false);
        let mut ctx = Ctx::new();
        assert!(
            dispatch(
                &mut paged,
                &physical(ButtonCode::Backward, ButtonStatus::Pressed),
                &mut ctx,
            )
            .await
        );
        assert_eq!(paged.page(), 0);
    }

    #[tokio::test]
    async fn full_page_ignores_swipes() {
        let mut context = create_test_context().await;
        let mut paged = full_items(20);
        relayout_full(&mut paged, 600, 800, &mut context);
        let start = center(&full_area(600, 800));

        for dir in [Dir::West, Dir::East] {
            let mut ctx = Ctx::new();
            assert!(!dispatch(&mut paged, &swipe(dir, start), &mut ctx).await);
            assert_eq!(paged.page(), 0);
            assert!(ctx.outputs.is_empty());
            assert!(!ctx.pass.layout_dirty);
        }
    }

    #[tokio::test]
    async fn row_form_ignores_physical_buttons_and_still_swipes() {
        let mut context = create_test_context().await;
        let mut paged = chips(20);
        relayout(&mut paged, 600, &mut context);

        for code in [ButtonCode::Forward, ButtonCode::Backward] {
            for status in [
                ButtonStatus::Pressed,
                ButtonStatus::Released,
                ButtonStatus::Repeated,
            ] {
                let mut ctx = Ctx::new();
                assert!(!dispatch(&mut paged, &physical(code, status), &mut ctx).await);
                assert_eq!(paged.page(), 0);
            }
        }

        let start = center(&area(600));
        let mut ctx = Ctx::new();
        assert!(dispatch(&mut paged, &swipe(Dir::West, start), &mut ctx).await);
        assert_eq!(paged.page(), 1);
    }
}
