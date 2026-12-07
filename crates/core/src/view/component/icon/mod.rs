//! A named icon from the `icons` directory.
//!
//! The icon is a leaf that the layout measures at its pixmap size. Its render
//! blends the pixmap into the top-left corner of its rectangle, in one colour.

use std::cell::Cell;
use std::marker::PhantomData;

use taffy::{AvailableSpace, Size, Style};

use crate::color::{Color, TEXT_NORMAL};
use crate::device::{AppContext, DeviceIdentity, DevicePaths as _};
use crate::icons::IconName;
use crate::view::icon::load_icon_pixmap;

use super::{Component, LaidOut};

/// A named icon that emits nothing. It is generic over the message type of its
/// parent, so that the parent can hold it as an unmapped child.
#[derive(crate::view::component::Component)]
pub struct Icon<M> {
    #[rect]
    rect: LaidOut,
    name: IconName,
    color: Color,
    style: Style,
    measured: Cell<Option<(u16, Size<f32>)>>,
    message: PhantomData<fn() -> M>,
}

impl<M> Icon<M> {
    /// An icon from the `icons` directory, in the normal text colour.
    pub fn new(name: IconName) -> Self {
        Self {
            rect: LaidOut::default(),
            name,
            color: TEXT_NORMAL[1],
            style: Style::default(),
            measured: Cell::new(None),
            message: PhantomData,
        }
    }

    /// The colour the icon is drawn in.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Replaces the colour. The caller repaints.
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    /// The colour the icon is drawn in.
    pub fn color(&self) -> Color {
        self.color
    }

    /// The taffy style that places the icon in its parent.
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
}

impl<M> Component for Icon<M> {
    type Message = M;

    fn render(&self, context: &mut AppContext) {
        let dpi = context.device.dpi();
        let install_dir = context.device.install_dir();
        let pixmap = load_icon_pixmap(self.name.file_stem(), dpi, &install_dir)
            .unwrap_or_else(|| panic!("icon {:?} is missing from the icons directory", self.name));

        let (fb, _, _) = context.framebuffer_and_fonts();
        fb.draw_blended_pixmap(&pixmap, self.rect.min, self.color);
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    /// The pixmap's size. The pixmap is loaded once per dpi.
    fn measure(
        &self,
        context: &mut AppContext,
        _known: Size<Option<f32>>,
        _available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        let dpi = context.device.dpi();
        if let Some((measured_dpi, size)) = self.measured.get()
            && measured_dpi == dpi
        {
            return Some(size);
        }

        let install_dir = context.device.install_dir();
        let pixmap = load_icon_pixmap(self.name.file_stem(), dpi, &install_dir)
            .unwrap_or_else(|| panic!("icon {:?} is missing from the icons directory", self.name));
        let size = Size {
            width: pixmap.width as f32,
            height: pixmap.height as f32,
        };
        self.measured.set(Some((dpi, size)));
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::geom::{Point, Rectangle};
    use crate::view::component::layout::Layout;
    use crate::view::component::{Children, KOBO_SCREENS};
    use taffy::{AlignItems, JustifyContent};

    #[derive(crate::view::component::Component)]
    struct Parent {
        #[rect]
        rect: LaidOut,
        #[child]
        icon: Icon<()>,
    }

    impl Component for Parent {
        type Message = ();

        fn style(&self) -> Style {
            Style {
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Style::default()
            }
        }
    }

    #[tokio::test]
    async fn measure_is_the_pixmap_size() {
        let mut context = create_test_context().await;
        let dpi = context.device.dpi();
        let install_dir = context.device.install_dir();
        let pixmap = load_icon_pixmap("minus", dpi, &install_dir).expect("minus is installed");
        let icon = Icon::<()>::new(IconName::Minus);

        let size = icon
            .measure(
                &mut context,
                Size {
                    width: None,
                    height: None,
                },
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            )
            .expect("an icon is measured");

        assert_eq!(size.width, pixmap.width as f32);
        assert_eq!(size.height, pixmap.height as f32);
    }
    #[tokio::test]
    async fn the_icon_is_centred_at_every_resolution() {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let dpi = context.device.dpi();
        let install_dir = context.device.install_dir();
        let pixmap = load_icon_pixmap("plus", dpi, &install_dir).expect("plus is installed");
        for (width, height) in KOBO_SCREENS.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let bounds = Rectangle::new(Point::new(0, 0), Point::new(width, height));
            let mut parent = Parent {
                rect: LaidOut::default(),
                icon: Icon::new(IconName::Plus),
            };
            layout
                .compute(&mut parent, bounds, &mut context)
                .expect("layout succeeds");

            let placed = *parent.icon.rect();
            let label = format!("{width}x{height}");
            assert_eq!(placed.width(), pixmap.width, "width at {label}");
            assert_eq!(placed.height(), pixmap.height, "height at {label}");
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
