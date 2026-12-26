//! A container that splits its items into pages by their laid-out size.
//!
//! [`Paged`] owns every item and shows only the current page, plus a previous
//! and a next control when there is more than one page. It does not guess the
//! page size from one item: the first layout pass places all items in a row that
//! does not shrink, [`Component::laid_out`] reads their widths against the
//! width the container was given, and the split is fixed from those. Only the
//! items of the current page and the controls are shown afterwards, so the
//! last page never overflows.
//!
//! Settings lists are the next users of this container: any item type that
//! meets the contract on [`Paged`] can be paged.

use std::ops::Range;

use taffy::{
    AlignItems, Display, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Rect, Size, Style,
};

use crate::color::WHITE;
use crate::device::AppContext;
use crate::framebuffer::UpdateMode;
use crate::geom::{CycleDir, Dir};
use crate::gesture::GestureEvent;
use crate::icons::IconName;
use crate::view::Event;

use super::{
    AnyComponent, Button, Children, Component, Content, Ctx, LaidOut, Node, Tapped, hidden, node,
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
    item_widths: Vec<i32>,
    control_width: i32,
    pages: Vec<Range<usize>>,
}

/// A row of items that the container pages by size.
///
/// The container lays its children out as a row: the previous control, the items
/// of the current page, the next control. The controls sit at the two ends of the
/// row and the items are centred between them, so the controls do not move when a
/// page holds fewer items. The container splits the items into pages when it is
/// laid out, in [`Component::laid_out`], from the widths the items got, and asks
/// for another layout pass when the visible items change.
///
/// What an item type `T` has to satisfy:
///
/// - its style must not shrink (`flex_shrink: 0.0`), so that its laid-out width
///   is its natural width even when the row overflows;
/// - its width must not depend on the page it is on.
///
/// The container needs a definite width from its parent, for instance by
/// growing (`flex_grow: 1.0`) or by a percentage size: the pages are split
/// against it. An item wider than a page gets a page of its own.
///
/// The output of an item is reported with its index over all items in
/// [`PagedOutput::Item`]. The previous and next controls and the swipe gestures
/// turn the page and stay inside the container: tapping a control or swiping
/// left or right over the list repaints the container and marks the layout dirty.
/// A page turn is reported as [`PagedOutput::Page`], so the owner can keep the
/// page across a rebuild with [`Paged::with_page`]. Whoever replaces the items
/// with [`Paged::set_items`] must relayout.
#[derive(crate::view::component::Component)]
pub struct Paged<T: Children + 'static> {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_previous)]
    previous: Button,
    #[child(on = Self::on_item)]
    items: Vec<T>,
    #[child(on = Self::on_next)]
    next: Button,
    style: Style,
    gap: i32,
    page: usize,
    measured: Option<Measured>,
    widths_stale: bool,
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
    /// A container that pages `items`, starting on the first page.
    pub fn new(items: Vec<T>) -> Self {
        let none = LengthPercentageAuto::length(0.0);
        let free = LengthPercentageAuto::auto();
        Self {
            rect: LaidOut::default(),
            previous: control(PREVIOUS_ICON, none, free),
            items,
            next: control(NEXT_ICON, free, none),
            style: Style::default(),
            gap: 0,
            page: 0,
            measured: None,
            widths_stale: false,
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
    /// The container is always a centred flex row: `display`, `flex_direction`
    /// and `gap` are overridden, and `align_items` and `justify_content` default
    /// to centre when the style leaves them unset.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The space in pixels between items, and between the controls and the items.
    pub fn with_gap(mut self, gap: i32) -> Self {
        self.set_gap(gap);
        self
    }

    /// Sets the gap on a container already in use, as [`Paged::with_gap`] does.
    /// The caller relayouts.
    pub fn set_gap(&mut self, gap: i32) {
        self.gap = gap;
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
        self.next.set_disabled(self.page >= last);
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
        let available = self.rect.width() as i32;
        let visible = self.visible();
        let controls = self.controls_shown();
        let mut measured = self.measured.take().unwrap_or_else(|| Measured {
            item_widths: vec![0; self.items.len()],
            control_width: 0,
            pages: Vec::new(),
        });
        for index in visible {
            measured.item_widths[index] = width_of(&self.items[index] as &dyn AnyComponent);
        }
        if controls {
            measured.control_width = width_of(&self.previous);
        }
        measured.pages = split(
            &measured.item_widths,
            available,
            measured.control_width,
            self.gap,
        );
        self.page = self.page.min(measured.pages.len().saturating_sub(1));
        self.measured = Some(measured);
        self.sync_controls();
    }
}

fn width_of(node: &dyn AnyComponent) -> i32 {
    node.rect().width() as i32
}

/// Splits items of the given widths into pages that fit `available` pixels.
///
/// Everything on one page when it fits without controls. Otherwise the pages
/// fit between a control on each side, so every page holds at least one item
/// and the last page does not overflow.
fn split(widths: &[i32], available: i32, control: i32, gap: i32) -> Vec<Range<usize>> {
    if widths.is_empty() {
        return Vec::new();
    }
    let total = widths.iter().sum::<i32>() + gap * (widths.len() as i32 - 1);
    if total <= available {
        return std::iter::once(0..widths.len()).collect();
    }
    let capacity = available - 2 * (control + gap);
    let mut pages = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (index, width) in widths.iter().enumerate() {
        let needed = if index == start {
            *width
        } else {
            used + gap + width
        };
        if index > start && needed > capacity {
            pages.push(start..index);
            start = index;
            used = *width;
        } else {
            used = needed;
        }
    }
    pages.push(start..widths.len());
    pages
}

impl<T: Children + 'static> Component for Paged<T> {
    type Output = PagedOutput<T::Output>;

    async fn handle_event(&mut self, evt: &Event, ctx: &mut Ctx<Self::Output>) -> bool {
        match evt {
            Event::Gesture(GestureEvent::Swipe { dir, .. }) => match dir {
                Dir::West => {
                    self.turn(CycleDir::Next, ctx);
                    true
                }
                Dir::East => {
                    self.turn(CycleDir::Previous, ctx);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn layout(&self) -> Node<'_> {
        let visible = self.visible();
        let controls = self.controls_shown();
        Node::group(
            std::iter::once(if controls {
                node(&self.previous)
            } else {
                hidden(&self.previous)
            })
            .chain((0..self.items.len()).map(|index| {
                if visible.contains(&index) {
                    node(&self.items[index])
                } else {
                    hidden(&self.items[index])
                }
            }))
            .chain(std::iter::once(if controls {
                node(&self.next)
            } else {
                hidden(&self.next)
            })),
        )
    }

    fn render(&self, context: &mut AppContext) {
        let (fb, _, _) = context.framebuffer_and_fonts();
        fb.draw_rectangle(&self.rect, WHITE);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        let mut style = self.style.clone();
        style.display = Display::Flex;
        style.flex_direction = FlexDirection::Row;
        style.gap = Size {
            width: LengthPercentage::length(self.gap as f32),
            height: LengthPercentage::length(0.0),
        };
        if style.align_items == AlignItems::NORMAL {
            style.align_items = AlignItems::CENTER;
        }
        if style.justify_content == JustifyContent::NORMAL {
            style.justify_content = JustifyContent::CENTER;
        }
        style
    }

    fn laid_out(&mut self, _context: &mut AppContext) -> bool {
        if self.widths_stale {
            self.widths_stale = false;
            return true;
        }
        let before = (self.visible(), self.controls_shown());
        self.measure_pages();
        before != (self.visible(), self.controls_shown())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{KOBO_SCREENS, Paint, dispatch};
    use taffy::Dimension;

    const CHIP_WIDTH: f32 = 120.0;
    const CHIP_HEIGHT: f32 = 20.0;
    const GAP: i32 = 10;
    const LIST_HEIGHT: i32 = 100;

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
}
