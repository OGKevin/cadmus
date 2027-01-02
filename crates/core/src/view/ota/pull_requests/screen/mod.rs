//! The Pull request list screen component tree.
//!
//! The tree is a full-screen white column with the bar on top, then loading,
//! failure, empty or list content, and the confirmation layer last so it paints
//! on top and consumes input first.

mod bar;
mod confirm;
mod row;

use std::convert::Infallible;
use std::ops::Range;

use chrono::{DateTime, Utc};
use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Position, Rect, Size, Style,
};

use crate::color::WHITE;
use crate::device::AppContext;
use crate::fl;
use crate::font::Style as FontStyle;
use crate::geom::Rectangle;
use crate::unit::scale_by_dpi;
use crate::view::component::{
    Button, Children, Component, Content, Ctx, Dots, Label, LaidOut, Node, Paged, PagedOutput,
    Tapped, Text, node,
};

use super::model::{Entry, Failure, State};
use bar::{Bar, BarOutput};
use confirm::{Confirm, ConfirmOutput};
use row::{Chosen, Row};

/// What the Pull request list screen reports to its view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScreenOutput {
    Back,
    Refresh,
    Retry,
    Choose(usize),
    Page(usize),
    Cancel,
    Install,
}

/// The font size of a list row's status line and confirmation body text.
pub(super) const LIST_FONT_SIZE: u32 = 440;

/// The normal font in bold.
pub(super) fn bold_font() -> FontStyle {
    let mut style = crate::font::NORMAL_STYLE;
    style.weight = 700.0;
    style
}

/// The second line's font.
pub(super) fn list_font() -> FontStyle {
    let mut style = crate::font::NORMAL_STYLE;
    style.size = LIST_FONT_SIZE;
    style
}

/// The second line's bold font, for the Build status.
pub(super) fn list_bold_font() -> FontStyle {
    let mut style = list_font();
    style.weight = 700.0;
    style
}

/// How long ago `then` was, in whole minutes, hours or days.
pub(super) fn time_since(now: DateTime<Utc>, then: DateTime<Utc>) -> String {
    let seconds = now.signed_duration_since(then).num_seconds();
    if seconds < 60 {
        return fl!("time-since-now");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return fl!("time-since-minutes", count = minutes);
    }
    let hours = minutes / 60;
    if hours < 24 {
        return fl!("time-since-hours", count = hours);
    }
    let days = hours / 24;
    fl!("time-since-days", count = days)
}

#[derive(crate::view::component::Component)]
struct LoadingBody {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) label: Label,
    #[child]
    pub(super) dots: Dots,
    gap: f32,
}

impl LoadingBody {
    fn new(dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            label: Label::new(fl!("ota-pull-requests-loading")),
            dots: Dots::new(),
            gap: scale_by_dpi(4.0, dpi),
        }
    }

    fn step_dots(&mut self) -> Rectangle {
        self.dots.step();
        *self.dots.rect()
    }
}

impl Component for LoadingBody {
    type Output = Infallible;

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            gap: Size {
                width: LengthPercentage::length(self.gap),
                height: LengthPercentage::length(0.0),
            },
            ..Style::default()
        }
    }
}

#[derive(crate::view::component::Component)]
struct EmptyBody {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) text: Text,
    padding: f32,
}

impl EmptyBody {
    fn new(dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            text: Text::new(fl!("ota-pull-requests-empty")).with_style(Style {
                max_size: Size {
                    width: LengthPercentageAuto::percent(1.0),
                    height: LengthPercentageAuto::auto(),
                },
                ..Style::default()
            }),
            padding: scale_by_dpi(80.0, dpi),
        }
    }
}

impl Component for EmptyBody {
    type Output = Infallible;

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            padding: Rect {
                left: LengthPercentage::length(self.padding),
                right: LengthPercentage::length(self.padding),
                top: LengthPercentage::length(self.padding),
                bottom: LengthPercentage::length(self.padding),
            },
            ..Style::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailedOutput {
    Retry,
}

#[derive(crate::view::component::Component)]
struct FailedBody {
    #[rect]
    rect: LaidOut,
    #[child]
    pub(super) heading: Label,
    #[child]
    pub(super) reason: Text,
    #[child(on = Self::on_retry)]
    pub(super) retry: Button,
    padding: f32,
    gap: f32,
}

impl FailedBody {
    fn new(failure: Failure, dpi: u16) -> Self {
        let reason = match failure {
            Failure::Offline => fl!("notification-not-online"),
            Failure::Unreachable => fl!("ota-pull-requests-unreachable"),
            Failure::Rejected(code) => fl!("ota-pull-requests-rejected", code = code),
        };
        let button_style = Style {
            flex_shrink: 0.0,
            size: Size {
                width: Dimension::auto(),
                height: Dimension::length(scale_by_dpi(96.0, dpi)),
            },
            min_size: Size {
                width: LengthPercentageAuto::length(scale_by_dpi(280.0, dpi)),
                height: LengthPercentageAuto::auto(),
            },
            ..Style::default()
        };
        Self {
            rect: LaidOut::default(),
            heading: Label::new(fl!("ota-pull-requests-failed")).with_font(bold_font()),
            reason: Text::new(reason).with_style(Style {
                max_size: Size {
                    width: LengthPercentageAuto::percent(1.0),
                    height: LengthPercentageAuto::auto(),
                },
                ..Style::default()
            }),
            retry: Button::new(Content::Text(fl!("retry"))).with_style(button_style),
            padding: scale_by_dpi(80.0, dpi),
            gap: scale_by_dpi(48.0, dpi),
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_retry(&mut self, _: Tapped, ctx: &mut Ctx<FailedOutput>) {
        ctx.emit(FailedOutput::Retry);
    }
}

impl Component for FailedBody {
    type Output = FailedOutput;

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            gap: Size {
                width: LengthPercentage::length(0.0),
                height: LengthPercentage::length(self.gap),
            },
            padding: Rect {
                left: LengthPercentage::length(self.padding),
                right: LengthPercentage::length(self.padding),
                top: LengthPercentage::length(self.padding),
                bottom: LengthPercentage::length(self.padding),
            },
            ..Style::default()
        }
    }
}

/// The full-screen Pull request list tree for one state.
#[derive(crate::view::component::Component)]
pub(super) struct Screen {
    #[rect]
    rect: LaidOut,
    #[child(on = Self::on_bar)]
    bar: Bar,
    #[child]
    loading: Option<LoadingBody>,
    #[child(on = Self::on_failed)]
    failed: Option<FailedBody>,
    #[child]
    empty: Option<EmptyBody>,
    #[child(on = Self::on_list)]
    list: Option<Paged<Row>>,
    #[child(on = Self::on_confirm)]
    confirm: Option<Confirm>,
}

fn visible_range(list: &Paged<Row>) -> Range<usize> {
    let items = list.items();
    let visible = list.visible_items();
    let Some(first) = visible.first() else {
        return 0..0;
    };
    let Some(start) = items.iter().position(|row| std::ptr::eq(row, first)) else {
        return 0..0;
    };
    start..start + visible.len()
}

impl Screen {
    /// Builds the screen for `state` at `now` for a display of `dpi` with
    /// `color_samples` samples per pixel.
    pub(super) fn new(state: &State, now: DateTime<Utc>, dpi: u16, color_samples: usize) -> Self {
        let refresh = matches!(state, State::Listed(_));
        let mut screen = Self {
            rect: LaidOut::default(),
            bar: Bar::new(dpi, refresh),
            loading: None,
            failed: None,
            empty: None,
            list: None,
            confirm: None,
        };
        match state {
            State::Loading => {
                screen.loading = Some(LoadingBody::new(dpi));
            }
            State::Failed(failure) => {
                screen.failed = Some(FailedBody::new(*failure, dpi));
            }
            State::Listed(listed) => {
                if listed.entries.is_empty() {
                    screen.empty = Some(EmptyBody::new(dpi));
                } else {
                    let rows = listed
                        .entries
                        .iter()
                        .map(|entry| Row::new(entry, now, dpi, color_samples))
                        .collect();
                    let mut list =
                        Paged::full_page(rows)
                            .with_page(listed.page)
                            .with_style(Style {
                                flex_grow: 1.0,
                                flex_basis: Dimension::length(0.0),
                                flex_shrink: 0.0,
                                size: Size {
                                    width: Dimension::percent(1.0),
                                    height: Dimension::auto(),
                                },
                                ..Style::default()
                            });
                    list.set_paused(listed.confirming.is_some());
                    screen.list = Some(list);
                }
                screen.confirm = listed
                    .confirming
                    .as_ref()
                    .map(|confirmation| Confirm::new(confirmation, now, dpi));
            }
        }
        screen
    }

    /// Updates one row in place; the caller relayouts and repaints it.
    pub(super) fn set_entry(&mut self, index: usize, entry: &Entry, now: DateTime<Utc>) {
        if let Some(list) = &mut self.list
            && let Some(row) = list.items_mut().get_mut(index)
        {
            row.set_entry(entry, now);
        }
    }

    /// The laid-out rectangle of a row on the page being shown.
    pub(super) fn row_rect(&self, index: usize) -> Option<Rectangle> {
        let list = self.list.as_ref()?;
        if !visible_range(list).contains(&index) {
            return None;
        }
        list.items().get(index).map(|row| *row.rect())
    }

    /// The entry indices on the page being shown.
    pub(super) fn visible_rows(&self) -> Range<usize> {
        self.list.as_ref().map_or(0..0, visible_range)
    }

    /// The zero-based page being shown.
    pub(super) fn page(&self) -> usize {
        self.list.as_ref().map_or(0, |list| list.page())
    }

    /// Steps every visible waiting-dots component and returns their rectangles.
    pub(super) fn step_dots(&mut self) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        if let Some(loading) = &mut self.loading {
            rects.push(loading.step_dots());
        }
        let Some(list) = &mut self.list else {
            return rects;
        };
        let range = visible_range(list);
        for index in range {
            if let Some(row) = list.items_mut().get_mut(index)
                && let Some(rect) = row.step_dots()
            {
                rects.push(rect);
            }
        }
        rects
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(output = ?output))
    )]
    async fn on_bar(&mut self, output: BarOutput, ctx: &mut Ctx<ScreenOutput>) {
        match output {
            BarOutput::Back => ctx.emit(ScreenOutput::Back),
            BarOutput::Refresh => ctx.emit(ScreenOutput::Refresh),
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_failed(&mut self, _: FailedOutput, ctx: &mut Ctx<ScreenOutput>) {
        ctx.emit(ScreenOutput::Retry);
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(output = ?output))
    )]
    async fn on_list(&mut self, output: PagedOutput<Chosen>, ctx: &mut Ctx<ScreenOutput>) {
        match output {
            PagedOutput::Item(index, Chosen) => ctx.emit(ScreenOutput::Choose(index)),
            PagedOutput::Page(page) => ctx.emit(ScreenOutput::Page(page)),
        }
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(output = ?output))
    )]
    async fn on_confirm(&mut self, output: ConfirmOutput, ctx: &mut Ctx<ScreenOutput>) {
        match output {
            ConfirmOutput::Cancel => ctx.emit(ScreenOutput::Cancel),
            ConfirmOutput::Install => ctx.emit(ScreenOutput::Install),
        }
    }
}

impl Component for Screen {
    type Output = ScreenOutput;

    fn layout(&self) -> Node<'_> {
        let mut children = vec![node(&self.bar)];
        if let Some(loading) = &self.loading {
            children.push(node(loading));
        }
        if let Some(failed) = &self.failed {
            children.push(node(failed));
        }
        if let Some(empty) = &self.empty {
            children.push(node(empty));
        }
        if let Some(list) = &self.list {
            children.push(node(list));
        }
        if let Some(confirm) = &self.confirm {
            children.push(node(confirm));
        }
        Node::group(children)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    fn render(&self, context: &mut AppContext) {
        let (fb, _) = context.framebuffer_with_dpi();
        fb.draw_rectangle(&self.rect, WHITE);
    }

    fn opaque(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        Style {
            position: Position::Relative,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::STRETCH,
            justify_content: JustifyContent::FLEX_START,
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::percent(1.0),
            },
            ..Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{Accent, TEXT_NORMAL};
    use crate::context::test_helpers::create_test_context;
    use crate::device::{AppContext, DeviceCapabilities as _, DeviceHardware as _};
    use crate::font::{NORMAL_STYLE, font_from_style};
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use crate::github::builds::{BuildStatus, NoBuildReason};
    use crate::github::types::{PrBase, PrHead, PrRepo, PrUser, PullRequest};
    use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
    use crate::unit::scale_by_dpi;
    use crate::view::component::{Children, KOBO_SCREENS, LegacyAdapter};
    use crate::view::ota::pull_requests::model::{Confirmation, EntryStatus, Listed};
    use crate::view::{BIG_BAR_HEIGHT, Event, RenderQueue, hub_channel};
    use chrono::Duration as ChronoDuration;

    fn real_dpi(width: i32, height: i32) -> u16 {
        match (width.min(height), width.max(height)) {
            (600, 800) => 167,
            (758, 1024) => 212,
            (1080, 1440) => 265,
            _ => 300,
        }
    }

    fn now() -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_700_000_000, 0).expect("valid timestamp")
    }

    fn bounds(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn pull_request(
        number: u32,
        title: &str,
        author: &str,
        draft: bool,
        fork: bool,
        updated_at: Option<DateTime<Utc>>,
    ) -> PullRequest {
        let repo = |name: &str| {
            Some(PrRepo {
                full_name: name.to_owned(),
            })
        };
        PullRequest {
            number,
            title: title.to_owned(),
            user: Some(PrUser {
                login: author.to_owned(),
            }),
            draft,
            head: PrHead {
                sha: format!("{number:x}abcdef0123456789abcdef0123456789abcdef"),
                repo: repo(if fork { "fork/repo" } else { "origin/repo" }),
            },
            base: PrBase {
                repo: repo("origin/repo"),
            },
            updated_at,
            body: None,
            html_url: String::new(),
            state: "open".to_owned(),
            merged_at: None,
        }
    }

    fn entry(
        number: u32,
        status: EntryStatus,
        title: &str,
        author: &str,
        draft: bool,
        fork: bool,
        updated_at: Option<DateTime<Utc>>,
    ) -> Entry {
        Entry {
            pull_request: pull_request(number, title, author, draft, fork, updated_at),
            status,
        }
    }

    fn listed(entries: Vec<Entry>, page: usize, confirming: Option<Confirmation>) -> State {
        State::Listed(Listed {
            entries,
            page,
            confirming,
        })
    }

    fn all_statuses() -> Vec<EntryStatus> {
        vec![
            EntryStatus::Checking,
            EntryStatus::Known(BuildStatus::Ready {
                run_id: 1,
                finished: Some(now()),
            }),
            EntryStatus::Known(BuildStatus::Building {
                run_id: 2,
                steps_done: 11,
                steps_total: 18,
                started: Some(now()),
            }),
            EntryStatus::Known(BuildStatus::Failed {
                finished: Some(now()),
            }),
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Skipped)),
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Waiting)),
            EntryStatus::Known(BuildStatus::None(NoBuildReason::Expired)),
            EntryStatus::Unavailable,
        ]
    }

    fn long_title() -> String {
        "A Pull request title that is long enough to be cut off at the end of the row and to wrap over several lines in the confirmation box with ease".to_owned()
    }

    const LONG_AUTHOR: &str = "an-extremely-long-github-author-login-that-keeps-going-and-going";

    async fn lay_out(
        state: &State,
        now: DateTime<Utc>,
        width: i32,
        height: i32,
        context: &mut AppContext,
    ) -> LegacyAdapter<Screen> {
        let dpi = real_dpi(width, height);
        context.device.set_dpi(dpi);
        context.display.dims = (width as u32, height as u32);
        let screen = Screen::new(state, now, dpi, context.device.color_samples());
        LegacyAdapter::new(screen, bounds(width, height), |_| None).laid_out(context)
    }

    async fn send(
        adapter: &mut LegacyAdapter<Screen>,
        evt: &Event,
        context: &mut AppContext,
    ) -> (bool, Vec<ScreenOutput>) {
        let (hub, _rx) = hub_channel();
        let mut rq = RenderQueue::new();
        adapter.dispatch(evt, &hub, &mut rq, context).await
    }

    fn tap(point: Point) -> Event {
        Event::Gesture(GestureEvent::Tap(point))
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn physical(code: ButtonCode) -> Event {
        Event::Device(DeviceEvent::Button {
            time: 0.0,
            code,
            status: ButtonStatus::Pressed,
        })
    }

    #[test]
    fn time_since_boundaries() {
        let now = now();
        assert_eq!(time_since(now, now), fl!("time-since-now"));
        assert_eq!(
            time_since(now, now + ChronoDuration::seconds(10)),
            fl!("time-since-now")
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(59)),
            fl!("time-since-now")
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(60)),
            fl!("time-since-minutes", count = 1)
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(3599)),
            fl!("time-since-minutes", count = 59)
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(3600)),
            fl!("time-since-hours", count = 1)
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(86_399)),
            fl!("time-since-hours", count = 23)
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(86_400)),
            fl!("time-since-days", count = 1)
        );
        assert_eq!(
            time_since(now, now - ChronoDuration::seconds(2 * 86_400)),
            fl!("time-since-days", count = 2)
        );
    }

    #[tokio::test]
    async fn rows_fit_every_screen_with_every_status() {
        let mut context = create_test_context().await;
        let now = now();
        for (portrait_width, portrait_height) in KOBO_SCREENS {
            for (width, height) in [
                (portrait_width, portrait_height),
                (portrait_height, portrait_width),
            ] {
                let dpi = real_dpi(width, height);
                context.device.set_dpi(dpi);
                let expected_height = scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32;
                let descender =
                    -font_from_style(&mut context.fonts, &NORMAL_STYLE, dpi).descender();
                let ascender =
                    font_from_style(&mut context.fonts, &super::list_font(), dpi).ascender();
                let mut heights = Vec::new();
                for status in all_statuses() {
                    let state = listed(
                        vec![entry(
                            1,
                            status.clone(),
                            &long_title(),
                            LONG_AUTHOR,
                            true,
                            true,
                            Some(now - ChronoDuration::minutes(5)),
                        )],
                        0,
                        None,
                    );
                    let adapter = lay_out(&state, now, width, height, &mut context).await;
                    let screen = adapter.component();
                    let display = bounds(width, height);
                    assert_eq!(*screen.rect(), display, "{width}x{height}");

                    let row_rect = screen.row_rect(0).expect("the only row is shown");
                    assert!(
                        display.contains(&row_rect),
                        "{width}x{height}: {row_rect:?}"
                    );
                    assert_eq!(row_rect.height() as i32, expected_height);
                    heights.push(row_rect.height());

                    let row = &screen.list.as_ref().expect("list").items()[0];
                    let title = *row.title.rect();
                    let status_rect = *row.status.rect();
                    let byline = *row.byline.rect();
                    assert!(row_rect.contains(&title), "title at {width}x{height}");
                    assert!(
                        row_rect.contains(&status_rect),
                        "status at {width}x{height}"
                    );
                    assert!(row_rect.contains(&byline), "byline at {width}x{height}");
                    let baseline_distance = byline.max.y - title.max.y;
                    assert!(
                        descender + ascender <= baseline_distance,
                        "title descender {descender} and second line ascender {ascender} \
                         exceed baseline distance {baseline_distance} at {width}x{height} \
                         for {status:?}"
                    );

                    let mut line_rects = vec![status_rect, byline];
                    if let Some(progress) = &row.progress {
                        let rect = *progress.rect();
                        assert!(row_rect.contains(&rect));
                        line_rects.push(rect);
                    }
                    if let Some(dots) = &row.dots {
                        let rect = *dots.rect();
                        assert!(row_rect.contains(&rect));
                        line_rects.push(rect);
                    }
                    let mut tags = Vec::new();
                    if let Some(draft) = &row.draft {
                        let rect = *draft.rect();
                        assert!(row_rect.contains(&rect));
                        tags.push(rect);
                    }
                    if let Some(fork) = &row.fork {
                        let rect = *fork.rect();
                        assert!(row_rect.contains(&rect));
                        tags.push(rect);
                    }
                    for tag in &tags {
                        assert!(
                            !status_rect.overlaps(tag),
                            "status {status_rect:?} overlaps tag {tag:?} at {width}x{height}"
                        );
                    }
                    line_rects.extend(tags);
                    for (index, rect) in line_rects.iter().enumerate() {
                        for other in &line_rects[index + 1..] {
                            assert!(
                                !rect.overlaps(other),
                                "{rect:?} overlaps {other:?} at {width}x{height}"
                            );
                        }
                    }
                }
                assert!(
                    heights.windows(2).all(|pair| pair[0] == pair[1]),
                    "row heights differ at {width}x{height}: {heights:?}"
                );
            }
        }
    }

    #[test]
    fn row_colours_follow_the_status_and_the_panel() {
        let now = now();
        let [_, normal, muted] = TEXT_NORMAL;
        for (color_samples, ready_status, building_status, failed_status, draft, fork) in [
            (1, normal, normal, muted, normal, normal),
            (
                3,
                Accent::Green.color(3),
                Accent::Blue.color(3),
                Accent::Red.color(3),
                Accent::Gray.color(3),
                Accent::Blue.color(3),
            ),
        ] {
            for status in all_statuses() {
                let state = listed(
                    vec![entry(
                        1,
                        status.clone(),
                        "Title",
                        "author",
                        true,
                        true,
                        Some(now),
                    )],
                    0,
                    None,
                );
                let screen = Screen::new(&state, now, 300, color_samples);
                let row = &screen.list.as_ref().unwrap().items()[0];
                let ready = matches!(&status, EntryStatus::Known(BuildStatus::Ready { .. }));
                let building = matches!(&status, EntryStatus::Known(BuildStatus::Building { .. }));
                let text = if ready { normal } else { muted };
                let expected_status = match &status {
                    EntryStatus::Known(BuildStatus::Ready { .. }) => ready_status,
                    EntryStatus::Known(BuildStatus::Building { .. }) => building_status,
                    EntryStatus::Known(BuildStatus::Failed { .. }) => failed_status,
                    _ => muted,
                };
                let label = format!("{status:?} with {color_samples} samples");
                assert_eq!(row.title.color(), text, "{label}");
                assert_eq!(row.byline.color(), text, "{label}");
                assert_eq!(row.status.color(), expected_status, "{label}");
                assert_eq!(
                    row.draft.as_ref().unwrap().color(),
                    if ready { draft } else { muted },
                    "{label}"
                );
                assert_eq!(
                    row.fork.as_ref().unwrap().color(),
                    if ready { fork } else { muted },
                    "{label}"
                );
                assert_eq!(row.progress.is_some(), building, "{label}");
                assert_eq!(
                    row.dots.is_some(),
                    matches!(&status, EntryStatus::Checking),
                    "{label}"
                );
            }
        }
    }

    #[tokio::test]
    async fn byline_without_updated_at_shows_only_the_author() {
        let mut context = create_test_context().await;
        let now = now();
        let state = listed(
            vec![entry(
                1,
                EntryStatus::Known(BuildStatus::Ready {
                    run_id: 1,
                    finished: None,
                }),
                "Title",
                "octocat",
                false,
                false,
                None,
            )],
            0,
            None,
        );
        let adapter = lay_out(&state, now, 800, 600, &mut context).await;
        let row = &adapter.component().list.as_ref().unwrap().items()[0];
        assert_eq!(row.byline.text(), "octocat");
        assert!(row.draft.is_none());
        assert!(row.fork.is_none());
    }

    #[tokio::test]
    async fn rows_consume_taps_and_ready_rows_choose_their_entry() {
        let mut context = create_test_context().await;
        let now = now();
        let ready = EntryStatus::Known(BuildStatus::Ready {
            run_id: 1,
            finished: Some(now),
        });
        let failed = EntryStatus::Known(BuildStatus::Failed {
            finished: Some(now),
        });
        let state = listed(
            vec![
                entry(1, failed, "Failed", "a", false, false, None),
                entry(2, ready.clone(), "Ready", "b", false, false, None),
            ],
            0,
            None,
        );
        let mut adapter = lay_out(&state, now, 600, 800, &mut context).await;
        let first = adapter.component().row_rect(0).unwrap();
        let (handled, outputs) = send(&mut adapter, &tap(center(&first)), &mut context).await;
        assert!(handled);
        assert!(outputs.is_empty());

        let second = adapter.component().row_rect(1).unwrap();
        let (handled, outputs) = send(&mut adapter, &tap(center(&second)), &mut context).await;
        assert!(handled);
        assert_eq!(outputs, vec![ScreenOutput::Choose(1)]);
    }

    #[tokio::test]
    async fn tapping_a_ready_row_on_page_two_chooses_its_entry_index() {
        let mut context = create_test_context().await;
        let now = now();
        let ready = EntryStatus::Known(BuildStatus::Ready {
            run_id: 1,
            finished: Some(now),
        });
        let entries = (0..10)
            .map(|number| entry(number + 1, ready.clone(), "Ready", "a", false, false, None))
            .collect();
        let state = listed(entries, 1, None);
        let mut adapter = lay_out(&state, now, 600, 800, &mut context).await;
        let (page, range, rect) = {
            let screen = adapter.component();
            let range = screen.visible_rows();
            let rect = screen.row_rect(range.start).unwrap();
            (screen.page(), range, rect)
        };
        assert_eq!(page, 1);
        assert!(range.start > 0);
        let (handled, outputs) = send(&mut adapter, &tap(center(&rect)), &mut context).await;
        assert!(handled);
        assert_eq!(outputs, vec![ScreenOutput::Choose(range.start)]);
    }

    #[tokio::test]
    async fn confirmation_is_modal_and_taps_outside_cancel() {
        let mut context = create_test_context().await;
        let now = now();
        let ready = entry(
            7,
            EntryStatus::Known(BuildStatus::Ready {
                run_id: 11,
                finished: Some(now - ChronoDuration::hours(2)),
            }),
            &long_title(),
            LONG_AUTHOR,
            true,
            true,
            Some(now),
        );
        let confirmation = ready
            .confirmation()
            .expect("ready entry has a confirmation");
        let state = listed(vec![ready], 0, Some(confirmation));
        let mut adapter = lay_out(&state, now, 800, 600, &mut context).await;
        let box_rect = {
            let screen = adapter.component();
            let confirm = screen.confirm.as_ref().expect("confirmation open");
            *confirm.frame.rect()
        };
        let display = bounds(800, 600);
        assert!(display.contains(&box_rect), "{box_rect:?}");

        let (handled, outputs) = send(
            &mut adapter,
            &tap(Point::new(box_rect.min.x + 2, box_rect.min.y + 2)),
            &mut context,
        )
        .await;
        assert!(handled);
        assert!(outputs.is_empty());

        let (handled, outputs) = send(&mut adapter, &tap(Point::new(0, 0)), &mut context).await;
        assert!(handled);
        assert_eq!(outputs, vec![ScreenOutput::Cancel]);

        let row_rect = adapter.component().row_rect(0).unwrap();
        let overlap = row_rect
            .intersection(&box_rect)
            .expect("a row lies under the confirmation box");
        let (_, outputs) = send(&mut adapter, &tap(center(&overlap)), &mut context).await;
        assert!(!outputs.contains(&ScreenOutput::Choose(0)));
        assert!(!outputs.contains(&ScreenOutput::Back));

        let page = adapter.component().page();
        let (handled, outputs) =
            send(&mut adapter, &physical(ButtonCode::Forward), &mut context).await;
        assert!(handled);
        assert!(outputs.is_empty());
        assert_eq!(adapter.component().page(), page);

        let (cancel_center, install_center) = {
            let screen = adapter.component();
            let confirm = screen.confirm.as_ref().expect("confirmation open");
            (
                center(confirm.cancel.rect()),
                center(confirm.install.rect()),
            )
        };
        let (handled, outputs) = send(&mut adapter, &tap(cancel_center), &mut context).await;
        assert!(handled);
        assert_eq!(outputs, vec![ScreenOutput::Cancel]);
        let (handled, outputs) = send(&mut adapter, &tap(install_center), &mut context).await;
        assert!(handled);
        assert_eq!(outputs, vec![ScreenOutput::Install]);
    }

    #[tokio::test]
    async fn confirmation_box_fits_every_screen_with_a_long_title_and_fork() {
        let mut context = create_test_context().await;
        let now = now();
        for title in [long_title(), "W".repeat(256)] {
            for (portrait_width, portrait_height) in KOBO_SCREENS {
                for (width, height) in [
                    (portrait_width, portrait_height),
                    (portrait_height, portrait_width),
                ] {
                    let ready = entry(
                        7,
                        EntryStatus::Known(BuildStatus::Ready {
                            run_id: 11,
                            finished: Some(now - ChronoDuration::hours(2)),
                        }),
                        &title,
                        LONG_AUTHOR,
                        true,
                        true,
                        Some(now),
                    );
                    let confirmation = ready.confirmation().unwrap();
                    let state = listed(vec![ready], 0, Some(confirmation));
                    let adapter = lay_out(&state, now, width, height, &mut context).await;
                    let screen = adapter.component();
                    let confirm = screen.confirm.as_ref().expect("confirmation open");
                    let box_rect = *confirm.frame.rect();
                    let display = bounds(width, height);
                    assert!(
                        display.contains(&box_rect),
                        "box {box_rect:?} leaves {display:?} at {width}x{height}"
                    );
                    let expected_width = (width as f32 * 0.84).round() as u32;
                    assert!(
                        box_rect.width().abs_diff(expected_width) <= 2,
                        "box width {} at {width}x{height}",
                        box_rect.width()
                    );
                    assert!(box_rect.contains(confirm.title.rect()));
                    assert!(box_rect.contains(confirm.author.rect()));
                    assert!(box_rect.contains(confirm.build.rect()));
                    let fork = confirm.fork.as_ref().unwrap();
                    assert!(box_rect.contains(fork.rect()));
                    assert!(fork.rect().contains(fork.text.rect()));
                    let cancel = *confirm.cancel.rect();
                    let install = *confirm.install.rect();
                    assert!(box_rect.contains(&cancel));
                    assert!(box_rect.contains(&install));
                    assert!(cancel.width().abs_diff(install.width()) <= 1);
                    assert!(cancel.max.x <= install.min.x);
                    assert_eq!(
                        confirm.title.text(),
                        fl!("ota-pull-request-title", number = 7, title = title.as_str())
                    );
                    assert_eq!(
                        confirm.author.text(),
                        fl!("ota-confirm-author", author = LONG_AUTHOR)
                    );
                    assert_eq!(
                        confirm.build.text(),
                        fl!(
                            "ota-confirm-build",
                            commit = "7abcdef",
                            age = fl!("time-since-hours", count = 2)
                        )
                    );
                    assert_eq!(
                        confirm.fork.as_ref().unwrap().text.text(),
                        fl!("ota-confirm-fork")
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn confirmation_build_undated_and_non_fork() {
        let mut context = create_test_context().await;
        let now = now();
        let confirmation = Confirmation {
            number: 12,
            title: "Title".to_owned(),
            author: "octocat".to_owned(),
            fork: false,
            head_sha: "abcdef1234567890".to_owned(),
            run_id: 3,
            finished: None,
        };
        let state = listed(
            vec![entry(
                12,
                EntryStatus::Known(BuildStatus::Ready {
                    run_id: 3,
                    finished: None,
                }),
                "Title",
                "octocat",
                false,
                false,
                None,
            )],
            0,
            Some(confirmation),
        );
        let adapter = lay_out(&state, now, 800, 600, &mut context).await;
        let confirm = adapter
            .component()
            .confirm
            .as_ref()
            .expect("confirmation open");
        assert!(confirm.fork.is_none());
        assert_eq!(
            confirm.build.text(),
            fl!("ota-confirm-build-undated", commit = "abcdef1")
        );
    }

    #[tokio::test]
    async fn back_and_refresh_work_in_every_state() {
        let mut context = create_test_context().await;
        let now = now();
        let ready = EntryStatus::Known(BuildStatus::Ready {
            run_id: 1,
            finished: Some(now),
        });
        let states = vec![
            State::Loading,
            State::Failed(Failure::Offline),
            State::Failed(Failure::Unreachable),
            State::Failed(Failure::Rejected(403)),
            listed(Vec::new(), 0, None),
            listed(
                vec![entry(1, ready, "Title", "a", false, false, None)],
                0,
                None,
            ),
        ];
        for state in states {
            let mut adapter = lay_out(&state, now, 600, 800, &mut context).await;
            let screen = adapter.component();
            let bar_rect = *screen.bar.rect();
            let title_rect = *screen.bar.title.rect();
            assert!(((title_rect.min.x + title_rect.max.x) - 600).abs() <= 2);
            assert!(bar_rect.contains(&title_rect));
            let back = *screen.bar.back.rect();
            assert!(bar_rect.contains(&back));
            if let Some(refresh) = &screen.bar.refresh {
                let refresh_rect = *refresh.rect();
                assert!(bar_rect.contains(&refresh_rect));
                assert!(!title_rect.overlaps(&refresh_rect));
            }
            assert!(!title_rect.overlaps(&back));
            let refresh_shown = screen.bar.refresh.is_some();
            assert_eq!(refresh_shown, matches!(&state, State::Listed(_)));
            let (handled, outputs) = send(&mut adapter, &tap(center(&back)), &mut context).await;
            assert!(handled);
            assert_eq!(outputs, vec![ScreenOutput::Back]);
        }
    }

    #[tokio::test]
    async fn empty_and_failed_states_report_retry_and_refresh() {
        let mut context = create_test_context().await;
        let now = now();
        let mut adapter = lay_out(&listed(Vec::new(), 0, None), now, 600, 800, &mut context).await;
        assert_eq!(
            adapter.component().empty.as_ref().unwrap().text.text(),
            fl!("ota-pull-requests-empty")
        );
        let refresh = *adapter
            .component()
            .bar
            .refresh
            .as_ref()
            .expect("refresh on empty list")
            .rect();
        let (_, outputs) = send(&mut adapter, &tap(center(&refresh)), &mut context).await;
        assert_eq!(outputs, vec![ScreenOutput::Refresh]);

        for (failure, expected) in [
            (Failure::Offline, fl!("notification-not-online")),
            (Failure::Unreachable, fl!("ota-pull-requests-unreachable")),
            (
                Failure::Rejected(403),
                fl!("ota-pull-requests-rejected", code = 403),
            ),
        ] {
            let mut adapter = lay_out(&State::Failed(failure), now, 600, 800, &mut context).await;
            let retry = {
                let failed = adapter.component().failed.as_ref().expect("failed body");
                assert_eq!(failed.heading.text(), fl!("ota-pull-requests-failed"));
                assert_eq!(failed.reason.text(), expected);
                *failed.retry.rect()
            };
            let (_, outputs) = send(&mut adapter, &tap(center(&retry)), &mut context).await;
            assert_eq!(outputs, vec![ScreenOutput::Retry]);
        }

        let adapter = lay_out(&State::Loading, now, 600, 800, &mut context).await;
        let screen = adapter.component();
        assert_eq!(
            screen.loading.as_ref().expect("loading body").label.text(),
            fl!("ota-pull-requests-loading")
        );
        assert!(screen.bar.refresh.is_none());
        assert_eq!(screen.visible_rows(), 0..0);
        assert!(screen.row_rect(0).is_none());
    }

    #[tokio::test]
    async fn step_dots_steps_only_visible_checking_rows_and_loading_dots() {
        let mut context = create_test_context().await;
        let now = now();
        let checking = EntryStatus::Checking;
        let entries = (0..10)
            .map(|number| {
                entry(
                    number + 1,
                    checking.clone(),
                    "Title",
                    "a",
                    false,
                    false,
                    None,
                )
            })
            .collect();
        let state = listed(entries, 0, None);
        let mut adapter = lay_out(&state, now, 600, 800, &mut context).await;
        let (range, before, expected) = {
            let screen = adapter.component();
            let range = screen.visible_rows();
            let before = screen.row_rect(range.start).unwrap();
            let expected = range
                .clone()
                .map(|index| {
                    *screen.list.as_ref().unwrap().items()[index]
                        .dots
                        .as_ref()
                        .unwrap()
                        .rect()
                })
                .collect::<Vec<_>>();
            (range, before, expected)
        };
        let rects = adapter.component_mut().step_dots();
        assert_eq!(rects, expected);
        assert_eq!(adapter.component().row_rect(range.start).unwrap(), before);

        let mut adapter = lay_out(&State::Loading, now, 600, 800, &mut context).await;
        let dots = *adapter.component().loading.as_ref().unwrap().dots.rect();
        let rects = adapter.component_mut().step_dots();
        assert_eq!(rects, vec![dots]);
        assert_eq!(
            *adapter.component().loading.as_ref().unwrap().dots.rect(),
            dots
        );
    }

    #[tokio::test]
    async fn set_entry_updates_a_row_in_place_without_changing_its_height() {
        let mut context = create_test_context().await;
        let now = now();
        let entry_one = entry(
            1,
            EntryStatus::Checking,
            "Title",
            "a",
            false,
            false,
            Some(now),
        );
        let state = listed(vec![entry_one], 0, None);
        let mut adapter = lay_out(&state, now, 600, 800, &mut context).await;
        let before = adapter.component().row_rect(0).unwrap();
        let screen = adapter.component_mut();
        let updated = entry(
            1,
            EntryStatus::Known(BuildStatus::Building {
                run_id: 2,
                steps_done: 11,
                steps_total: 18,
                started: Some(now),
            }),
            "Title",
            "a",
            false,
            false,
            Some(now),
        );
        screen.set_entry(0, &updated, now);
        adapter.relayout(&mut context);
        assert_eq!(adapter.component().row_rect(0).unwrap(), before);
        let row = &adapter.component().list.as_ref().unwrap().items()[0];
        assert_eq!(
            row.status.text(),
            fl!("ota-build-building", done = 11, total = 18)
        );
        assert!(row.progress.is_some());
        assert!(row.dots.is_none());
    }

    #[tokio::test]
    async fn screen_fills_its_rectangle_white() {
        let mut context = create_test_context().await;
        let now = now();
        let adapter = lay_out(&State::Loading, now, 600, 800, &mut context).await;
        let clip = bounds(600, 800);
        crate::view::component::render_tree(adapter.component(), &mut context, &clip);
        assert_eq!(context.device.framebuffer().get_pixel(0, 0), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(599, 799), WHITE);
    }
}
