use super::loading::LoadingView;
use super::{Bus, Event, Hub, Id, RenderQueue, View};
use crate::device::{AppContext, AppDevice};
use crate::fl;
use crate::font::Fonts;
use crate::geom::Rectangle;

/// Full-screen startup view shown while the app initialises.
///
/// Displays a static "Cadmus starting up…" message through a [`LoadingView`].
/// Drop the view just before constructing `Home` to hand off the screen.
pub struct StartupScreen {
    view: LoadingView,
}

impl StartupScreen {
    pub fn new(rect: Rectangle) -> StartupScreen {
        StartupScreen {
            view: LoadingView::new(rect, fl!("startup-loading").to_string(), None),
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(device, fonts)))]
    pub fn show(device: &mut AppDevice, fonts: &mut Fonts) -> anyhow::Result<()> {
        LoadingView::show(device, fonts, &fl!("startup-loading"), None)
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for StartupScreen {}

#[async_trait::async_trait(?Send)]
impl View for StartupScreen {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        self.view.handle_event(evt, hub, bus, rq, context).await
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context)))]
    fn render(&self, context: &mut AppContext, rect: Rectangle) {
        self.view.render(context, rect);
    }

    fn might_rotate(&self) -> bool {
        self.view.might_rotate()
    }

    fn rect(&self) -> &Rectangle {
        self.view.rect()
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        self.view.rect_mut()
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        self.view.children()
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        self.view.children_mut()
    }

    fn id(&self) -> Id {
        self.view.id()
    }
}
