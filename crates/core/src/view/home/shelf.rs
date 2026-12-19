use super::book::Book;
use crate::color::{SEPARATOR_NORMAL, WHITE};
use crate::device::AppContext;
use crate::device::DeviceIdentity as _;
use crate::framebuffer::UpdateMode;
use crate::geom::divide;
use crate::geom::{CycleDir, Dir, Rectangle, halves};
use crate::gesture::GestureEvent;
use crate::metadata::Info;
use crate::settings::{FirstColumn, SecondColumn};
use crate::unit::scale_by_dpi;
use crate::view::filler::Filler;
use crate::view::{BIG_BAR_HEIGHT, THICKNESS_MEDIUM};
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View};

pub struct Shelf {
    id: Id,
    pub rect: Rectangle,
    children: Vec<Box<dyn View>>,
    pub max_lines: usize,
    first_column: FirstColumn,
    second_column: SecondColumn,
    thumbnail_previews: bool,
}

impl Shelf {
    pub fn new(
        rect: Rectangle,
        first_column: FirstColumn,
        second_column: SecondColumn,
        thumbnail_previews: bool,
        dpi: u16,
    ) -> Shelf {
        let big_height = scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let max_lines = ((rect.height() as i32 + thickness) / big_height) as usize;
        Shelf {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            max_lines,
            first_column,
            second_column,
            thumbnail_previews,
        }
    }

    pub fn set_first_column(&mut self, first_column: FirstColumn) {
        self.first_column = first_column;
    }

    pub fn set_second_column(&mut self, second_column: SecondColumn) {
        self.second_column = second_column;
    }

    pub fn set_thumbnail_previews(&mut self, thumbnail_previews: bool) {
        self.thumbnail_previews = thumbnail_previews;
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    pub async fn update(&mut self, metadata: &[Info], rq: &mut RenderQueue, context: &AppContext) {
        self.children.clear();
        let dpi = context.device.dpi();
        let big_height = scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (small_thickness, big_thickness) = halves(thickness);
        let max_lines = ((self.rect.height() as i32 + thickness) / big_height) as usize;
        let book_heights = divide(self.rect.height() as i32, max_lines as i32);
        let mut y_pos = self.rect.min.y;

        for (index, info) in metadata.iter().enumerate() {
            let entry = async {
                let y_min = y_pos + if index > 0 { big_thickness } else { 0 };
                let y_max = y_pos + book_heights[index]
                    - if index < max_lines - 1 {
                        small_thickness
                    } else {
                        0
                    };

                let preview = if self.thumbnail_previews {
                    let existing = (context.library.thumbnail_preview(&info.file.path)).await;
                    if existing.is_none() {
                        tracing::debug!(path = %info.file.path.display(), "no preview");
                    }
                    existing
                } else {
                    None
                };

                let book = Book::new(
                    rect![self.rect.min.x, y_min, self.rect.max.x, y_max],
                    info.clone(),
                    index,
                    self.first_column,
                    self.second_column,
                    preview,
                );
                self.children.push(Box::new(book) as Box<dyn View>);

                if index < max_lines - 1 {
                    let separator = Filler::new(
                        rect![self.rect.min.x, y_max, self.rect.max.x, y_max + thickness],
                        SEPARATOR_NORMAL,
                    );
                    self.children.push(Box::new(separator) as Box<dyn View>);
                }

                y_pos += book_heights[index];
            };
            #[cfg(feature = "tracing")]
            let entry = {
                use tracing::Instrument as _;
                entry.instrument(tracing::info_span!("processing metadata entry", info = ?info))
            };
            entry.await;
        }

        if metadata.len() < max_lines {
            let y_start = y_pos + if metadata.is_empty() { 0 } else { thickness };
            let filler = Filler::new(
                rect![self.rect.min.x, y_start, self.rect.max.x, self.rect.max.y],
                WHITE,
            );
            self.children.push(Box::new(filler) as Box<dyn View>);
        }

        self.max_lines = max_lines;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Partial));
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Shelf {}

#[async_trait::async_trait(?Send)]
impl View for Shelf {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        skip(self, _hub, bus, _rq, _context),
        fields(event = ?evt),
        ret(level=tracing::Level::TRACE)
    ))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        _hub: &Hub,
        bus: &mut Bus,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Gesture(GestureEvent::Swipe { dir, start, .. }) if self.rect.includes(start) => {
                match dir {
                    Dir::West => {
                        bus.push_back(Event::Page(CycleDir::Next));
                        true
                    }
                    Dir::East => {
                        bus.push_back(Event::Page(CycleDir::Previous));
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _rect, _context), fields(rect = ?_rect
    )))]
    fn render(&self, _context: &mut AppContext, _rect: Rectangle) {}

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
