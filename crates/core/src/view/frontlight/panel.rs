//! The frontlight panel component and the outputs it reports to its view.
//!
//! The panel fills the display with a column of a spacer, a framed body and a
//! second spacer. The spacers share the free height one to two, so the framed
//! body sits one third down the screen. The body holds the title, the sliders,
//! the buttons and the presets when there are any.

use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Position, Rect, Size, Style,
};

use crate::fl;
use crate::frontlight::LightLevels;
use crate::geom::Rectangle;
use crate::view::component::{
    Button, Changed, Children, Closed, Component, Content, Ctx, Frame, Label, LaidOut, Node,
    PresetsList, PresetsOutput, SliderWithButtons, Stack, Tapped, TitleBar, hidden, node, spacer,
};

use super::{Metrics, State};

/// What the panel reports to the view that owns it.
#[derive(Debug, Clone, Copy)]
pub(super) enum PanelOutput {
    /// Close the window.
    Close,
    /// Save the current levels as a new preset.
    Save,
    /// Guess the levels from the light sensor and the presets.
    Guess,
    /// Load the preset at the given index.
    Load(usize),
    /// Open the menu of the preset at the given index, anchored to a rectangle.
    Menu(Rectangle, usize),
    /// The presets row turned to the page at this zero-based index.
    Page(usize),
    /// A slider changed the levels.
    Levels(LightLevels),
}

/// The frontlight panel: a framed column of the title, sliders, buttons and
/// presets, inside a full-display column of two spacers.
#[derive(crate::view::component::Component)]
pub(super) struct Panel {
    #[rect]
    rect: LaidOut,
    #[child]
    frame: Frame,
    #[child(on = Self::on_title)]
    pub(super) title: TitleBar,
    #[child]
    pub(super) intensity_label: Label,
    #[child]
    pub(super) warmth_label: Option<Label>,
    #[child(on = Self::on_intensity)]
    pub(super) intensity: SliderWithButtons,
    #[child(on = Self::on_warmth)]
    pub(super) warmth: Option<SliderWithButtons>,
    #[child(on = Self::on_save)]
    pub(super) save: Button,
    #[child(on = Self::on_guess)]
    pub(super) guess: Button,
    #[child(on = Self::on_presets)]
    pub(super) presets: Option<PresetsList>,
    levels: LightLevels,
    metrics: Metrics,
}

/// A style of auto width and the given fixed height that never shrinks.
fn fixed_height(height: i32) -> Style {
    Style {
        size: Size {
            width: Dimension::auto(),
            height: Dimension::length(height as f32),
        },
        flex_shrink: 0.0,
        ..Style::default()
    }
}

/// A label row centred on its slider, as tall as the slider.
fn label_row<'a>(label: &'a Label, height: i32) -> Stack<'a> {
    Stack::row([node(label)])
        .with_style(fixed_height(height))
        .align_items(AlignItems::CENTER)
}

impl Panel {
    /// Builds the panel from the view's state and the font metrics.
    pub(super) fn new(state: &State, metrics: &Metrics) -> Self {
        let em = metrics.em as f32;
        let small = metrics.small;

        let slider = |value: f32| {
            SliderWithButtons::new(value, 0.0, 100.0, metrics.dpi).with_style(fixed_height(small))
        };
        let button_style = Style {
            size: Size {
                width: Dimension::length((metrics.button_label_width + 2 * metrics.em) as f32),
                height: Dimension::length((4 * metrics.x_height) as f32),
            },
            flex_shrink: 0.0,
            ..Style::default()
        };
        let frame_side = LengthPercentageAuto::length(em);
        let presets_side =
            LengthPercentageAuto::length((metrics.thickness + 4 * metrics.em) as f32);

        Self {
            rect: LaidOut::default(),
            frame: Frame::new(metrics.dpi).with_style(Style {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                margin: Rect {
                    left: frame_side,
                    right: frame_side,
                    top: LengthPercentageAuto::length(0.0),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                ..Style::default()
            }),
            title: TitleBar::new(fl!("frontlight-title"), metrics.dpi).with_style(Style {
                position: Position::Relative,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                margin: Rect {
                    left: LengthPercentageAuto::length(-em),
                    right: LengthPercentageAuto::length(-em),
                    top: LengthPercentageAuto::length(-em),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                padding: Rect {
                    left: LengthPercentage::length(0.0),
                    right: LengthPercentage::length(0.0),
                    top: LengthPercentage::length(em),
                    bottom: LengthPercentage::length(0.0),
                },
                ..fixed_height(small + metrics.em)
            }),
            intensity_label: Label::new(fl!("frontlight-intensity")),
            warmth_label: state
                .natural_light
                .then(|| Label::new(fl!("frontlight-warmth"))),
            intensity: slider(f32::from(state.levels.intensity)),
            warmth: state
                .natural_light
                .then(|| slider(f32::from(state.levels.warmth))),
            save: Button::new(Content::Text(fl!("frontlight-save")))
                .with_style(button_style.clone()),
            guess: Button::new(Content::Text(fl!("frontlight-guess")))
                .with_style(button_style)
                .disabled(state.presets.len() < 2),
            presets: (!state.presets.is_empty()).then(|| {
                PresetsList::new(&state.presets, metrics.dpi)
                    .with_page(state.presets_page)
                    .with_style(Style {
                        margin: Rect {
                            left: presets_side,
                            right: presets_side,
                            top: LengthPercentageAuto::length(0.0),
                            bottom: LengthPercentageAuto::length(0.0),
                        },
                        ..fixed_height(small)
                    })
            }),
            levels: state.levels,
            metrics: *metrics,
        }
    }

    /// The laid-out rectangle of the frame, the footprint of the frontlight window.
    pub(super) fn footprint(&self) -> Rectangle {
        *self.frame.rect()
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_title(&mut self, _: Closed, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Close);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(changed = ?changed)))]
    async fn on_intensity(&mut self, changed: Changed, ctx: &mut Ctx<PanelOutput>) {
        self.levels.intensity = changed.value.into();
        ctx.emit(PanelOutput::Levels(self.levels));
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(changed = ?changed)))]
    async fn on_warmth(&mut self, changed: Changed, ctx: &mut Ctx<PanelOutput>) {
        self.levels.warmth = changed.value.into();
        ctx.emit(PanelOutput::Levels(self.levels));
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_save(&mut self, _: Tapped, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Save);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_guess(&mut self, _: Tapped, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Guess);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(output = ?output)))]
    async fn on_presets(&mut self, output: PresetsOutput, ctx: &mut Ctx<PanelOutput>) {
        match output {
            PresetsOutput::Load(index) => ctx.emit(PanelOutput::Load(index)),
            PresetsOutput::Menu(rect, index) => ctx.emit(PanelOutput::Menu(rect, index)),
            PresetsOutput::Page(page) => ctx.emit(PanelOutput::Page(page)),
        }
    }
}

impl Component for Panel {
    type Output = PanelOutput;

    fn layout(&self) -> Node<'_> {
        let em = self.metrics.em as f32;
        let small = self.metrics.small;

        let mut sliders = Stack::column([node(&self.intensity)]);
        if let Some(warmth) = &self.warmth {
            sliders = sliders.child(node(warmth));
        }
        let sliders = sliders.with_style(Style {
            flex_grow: 1.0,
            ..Style::default()
        });

        let sliders_block = if let Some(warmth_label) = &self.warmth_label {
            let labels = Stack::column([
                label_row(&self.intensity_label, small).into(),
                label_row(warmth_label, small).into(),
            ])
            .with_style(Style {
                size: Size {
                    width: Dimension::length(self.metrics.label_width as f32),
                    height: Dimension::auto(),
                },
                flex_shrink: 0.0,
                ..Style::default()
            })
            .align_items(AlignItems::FLEX_END);
            Stack::row([labels.into(), sliders.into()])
        } else {
            Stack::row([sliders.into()])
        }
        .align_items(AlignItems::START)
        .gap(em);

        let buttons = Stack::row([node(&self.save), node(&self.guess)])
            .with_style(Style {
                padding: Rect {
                    left: LengthPercentage::length(2.0 * em),
                    right: LengthPercentage::length(2.0 * em),
                    top: LengthPercentage::length(0.0),
                    bottom: LengthPercentage::length(0.0),
                },
                ..fixed_height(small)
            })
            .align_items(AlignItems::FLEX_END)
            .justify_content(JustifyContent::SPACE_BETWEEN);

        let mut body = Stack::column([node(&self.title), sliders_block.into(), buttons.into()])
            .padding((self.metrics.em - self.metrics.thickness) as f32);
        if let Some(presets) = &self.presets {
            body = body.child(node(presets));
        }
        if self.warmth_label.is_none() {
            body = body.child(hidden(&self.intensity_label));
        }

        Node::group([spacer(1.0), self.frame.around(body), spacer(2.0)])
    }

    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            ..Style::default()
        }
    }
}
