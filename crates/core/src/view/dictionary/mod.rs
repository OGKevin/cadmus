mod bottom_bar;

use self::bottom_bar::BottomBar;
use crate::color::BLACK;
use crate::device::AppContext;
use crate::device::DeviceCapabilities as _;
use crate::device::{DeviceIdentity as _, DevicePaths as _};
use crate::dictionary::language::matches as language_matches;
use crate::dictionary::{DictionaryId, Limits, LoadedDictionary, LookupEntry, Spelling};
use crate::document::html::XhtmlDocument;
use crate::document::{Document, Location};
use crate::fl;
use crate::framebuffer::{Pixmap, UpdateMode};
use crate::geom::{CycleDir, Dir, Point, Rectangle, halves};
use crate::gesture::GestureEvent;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
use crate::unit::scale_by_dpi;
use crate::view::common::{locate, locate_by_id};
use crate::view::common::{toggle_battery_menu, toggle_clock_menu, toggle_main_menu};
use crate::view::filler::Filler;
use crate::view::image::Image;
use crate::view::menu::{Menu, MenuKind};
use crate::view::named_input::NamedInput;
use crate::view::search_bar::SearchBar;
use crate::view::toggleable_keyboard::ToggleableKeyboard;
use crate::view::top_bar::{TopBar, TopBarVariant};
use crate::view::{Bus, Event, Hub, RenderData, RenderQueue, View};
use crate::view::{EntryId, EntryKind, ID_FEEDER, Id, ViewId};
use crate::view::{SMALL_BAR_HEIGHT, THICKNESS_MEDIUM};
use std::collections::BTreeMap;

const VIEWER_STYLESHEET: &str = "css/dictionary.css";
const USER_STYLESHEET: &str = "css/dictionary-user.css";

fn format_body(body: &str) -> String {
    let body = body.trim_end_matches('\n').trim_end_matches("</html>");
    if let Some(html_start) = body.find('<') {
        let prefix = body[..html_start].trim();
        let mut out = String::new();
        if !prefix.is_empty() {
            out.push_str(&format!("<p>{prefix}</p>\n"));
        }
        out.push_str(&body[html_start..]);
        out
    } else {
        format!("<pre>{body}</pre>")
    }
}

pub struct Dictionary {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    doc: XhtmlDocument,
    /// Source of what `doc` shows.
    content: String,
    location: usize,
    fuzzy: bool,
    query: String,
    language: String,
    target: Option<DictionaryId>,
    focus: Option<ViewId>,
}

/// Languages a dictionary explains: set by hand, or else from its source.
///
/// Languages set by hand are saved under the dictionary's ID. Older versions
/// saved them under its name.
fn effective_languages<'a>(
    id: &DictionaryId,
    dictionary: &'a LoadedDictionary,
    set_by_hand: &'a BTreeMap<String, Vec<String>>,
) -> &'a [String] {
    set_by_hand
        .get(&id.to_string())
        .or_else(|| set_by_hand.get(&dictionary.name))
        .unwrap_or(&dictionary.languages)
}

/// Saves the comma-separated languages in `text` for a dictionary. Without any
/// language, the dictionary goes back to the languages of its source.
///
/// Older versions saved languages under the dictionary's name, which several
/// dictionaries can share. Before that shared entry is removed, its languages
/// are copied to every other dictionary of the same name without its own entry,
/// so they keep working.
pub(crate) fn set_languages(context: &mut AppContext, id: &DictionaryId, text: &str) {
    let languages = text
        .split(',')
        .map(str::trim)
        .filter(|language| !language.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let loaded = context.dictionaries.current();
    let set_by_hand = &mut context.settings.dictionary.languages;
    if let Some(dictionary) = loaded.by_id.get(id)
        && let Some(shared) = set_by_hand.remove(&dictionary.name)
    {
        for (other_id, other) in &loaded.by_id {
            if other_id != id
                && other.name == dictionary.name
                && !set_by_hand.contains_key(&other_id.to_string())
            {
                set_by_hand.insert(other_id.to_string(), shared.clone());
            }
        }
    }
    if languages.is_empty() {
        set_by_hand.remove(&id.to_string());
    } else {
        set_by_hand.insert(id.to_string(), languages);
    }
}

fn should_search(book_language: &str, languages: &[String]) -> bool {
    book_language.is_empty() || languages.is_empty() || language_matches(book_language, languages)
}

fn target_label(context: &AppContext, target: Option<&DictionaryId>) -> String {
    match target {
        Some(id) => context
            .dictionaries
            .current()
            .by_id
            .get(id)
            .map(|entry| entry.label.clone())
            .unwrap_or_else(|| fl!("dictionary-all").to_string()),
        None => fl!("dictionary-all").to_string(),
    }
}

fn preselected_target<'a>(
    dictionaries: impl Iterator<Item = (&'a DictionaryId, &'a [String])>,
    book_language: &str,
) -> Option<DictionaryId> {
    let mut total = 0;
    let mut matches = 0;
    let mut match_id = None;
    let mut only_id = None;
    for (id, languages) in dictionaries {
        total += 1;
        only_id = Some(id);
        if !book_language.is_empty() && language_matches(book_language, languages) {
            matches += 1;
            match_id = Some(id);
        }
    }
    if matches == 1 {
        return match_id.cloned();
    }
    if total == 1 {
        return only_id.cloned();
    }
    None
}

#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
async fn query_to_content(
    query: &str,
    language: &str,
    fuzzy: bool,
    target: Option<&DictionaryId>,
    context: &mut AppContext,
) -> String {
    let loaded = context.dictionaries.current();
    let set_by_hand = &context.settings.dictionary.languages;
    let ids: Vec<DictionaryId> = loaded
        .by_id
        .iter()
        .filter(|(id, entry)| match target {
            Some(target) => target == *id,
            None => should_search(language, effective_languages(id, entry, set_by_hand)),
        })
        .map(|(id, _)| id.clone())
        .collect();
    let spelling = if fuzzy {
        Spelling::Similar
    } else {
        Spelling::Exact
    };

    let mut content = String::new();
    for answer in loaded.look_up(query, &ids, spelling, Limits::NONE).await {
        if answer.entries.is_empty() {
            continue;
        }
        if target.is_none() {
            let label = &loaded.by_id[&answer.dictionary].label;
            content.push_str(&format!(
                "<h1 class=\"dictname\">{}</h1>\n",
                label.replace('<', "&lt;").replace('>', "&gt;")
            ));
        }
        for LookupEntry { headword, body } in answer.entries {
            if !body.trim_start().starts_with("<h2") {
                content.push_str(&format!(
                    "<h2 class=\"headword\">{}</h2>\n",
                    headword.replace('<', "&lt;").replace('>', "&gt;")
                ));
            }
            content.push_str(&format_body(&body));
        }
    }

    if content.is_empty() {
        let message = if loaded.by_id.is_empty() {
            fl!("dictionary-install-hint")
        } else {
            fl!("dictionary-no-definitions")
        };
        content.push_str(&format!("<p class=\"info\">{message}</p>"));
    }

    content
}

impl Dictionary {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn new(
        rect: Rectangle,
        query: &str,
        language: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> Dictionary {
        let id = ID_FEEDER.next();
        let mut children = Vec::new();
        let dpi = context.device.dpi();
        let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (small_thickness, big_thickness) = halves(thickness);

        let top_bar = TopBar::new(
            rect![
                rect.min.x,
                rect.min.y,
                rect.max.x,
                rect.min.y + small_height - small_thickness
            ],
            TopBarVariant::Back,
            "Dictionary".to_string(),
            context,
        )
        .await;
        children.push(Box::new(top_bar) as Box<dyn View>);

        let separator = Filler::new(
            rect![
                rect.min.x,
                rect.min.y + small_height - small_thickness,
                rect.max.x,
                rect.min.y + small_height + big_thickness
            ],
            BLACK,
        );
        children.push(Box::new(separator) as Box<dyn View>);

        let search_bar = SearchBar::new(
            rect![
                rect.min.x,
                rect.min.y + small_height + big_thickness,
                rect.max.x,
                rect.min.y + 2 * small_height - small_thickness
            ],
            ViewId::DictionarySearchInput,
            "",
            query,
            context,
        );
        children.push(Box::new(search_bar) as Box<dyn View>);

        let separator = Filler::new(
            rect![
                rect.min.x,
                rect.min.y + 2 * small_height - small_thickness,
                rect.max.x,
                rect.min.y + 2 * small_height + big_thickness
            ],
            BLACK,
        );
        children.push(Box::new(separator) as Box<dyn View>);

        let loaded = context.dictionaries.current();
        let target = preselected_target(
            loaded.by_id.iter().map(|(id, entry)| {
                (
                    id,
                    effective_languages(id, entry, &context.settings.dictionary.languages),
                )
            }),
            language,
        );

        let image_rect = rect![
            rect.min.x,
            rect.min.y + 2 * small_height + big_thickness,
            rect.max.x,
            rect.max.y - small_height - small_thickness
        ];

        let image = Image::new(image_rect, Pixmap::new(1, 1, 1));
        children.push(Box::new(image) as Box<dyn View>);

        let mut doc = XhtmlDocument::new_from_memory("", &context.device.install_dir());
        doc.layout(
            image_rect.width(),
            image_rect.height(),
            context.settings.dictionary.font_size,
            dpi,
        );
        doc.set_margin_width(context.settings.dictionary.margin_width);
        doc.set_viewer_stylesheet(VIEWER_STYLESHEET);
        doc.set_user_stylesheet(USER_STYLESHEET);

        let separator = Filler::new(
            rect![
                rect.min.x,
                rect.max.y - small_height - small_thickness,
                rect.max.x,
                rect.max.y - small_height + big_thickness
            ],
            BLACK,
        );
        children.push(Box::new(separator) as Box<dyn View>);

        let bottom_bar = BottomBar::new(
            rect![
                rect.min.x,
                rect.max.y - small_height + big_thickness,
                rect.max.x,
                rect.max.y
            ],
            &target_label(context, target.as_ref()),
            false,
            false,
        );
        children.push(Box::new(bottom_bar) as Box<dyn View>);

        rq.add(RenderData::new(id, rect, UpdateMode::Gui));

        if query.is_empty() {
            hub.send((Event::Focus(Some(ViewId::DictionarySearchInput))).into())
                .ok();
        } else {
            hub.send((Event::Define(query.to_string())).into()).ok();
        }

        Dictionary {
            id,
            rect,
            children,
            doc,
            content: String::new(),
            location: 0,
            fuzzy: false,
            query: query.to_string(),
            language: language.to_string(),
            target,
            focus: None,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    pub fn toggle_title_menu(
        &mut self,
        rect: Rectangle,
        enable: Option<bool>,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(index) = locate_by_id(self, ViewId::TitleMenu) {
            if let Some(true) = enable {
                return;
            }

            rq.add(RenderData::expose(
                *self.child(index).rect(),
                UpdateMode::Gui,
            ));
            self.children.remove(index);
        } else {
            if let Some(false) = enable {
                return;
            }
            let entries = vec![EntryKind::Command(
                "Reload Dictionaries".to_string(),
                EntryId::ReloadDictionaries,
            )];
            let title_menu = Menu::new(
                rect,
                ViewId::TitleMenu,
                MenuKind::DropDown,
                entries,
                context,
            );
            rq.add(RenderData::new(
                title_menu.id(),
                *title_menu.rect(),
                UpdateMode::Gui,
            ));
            self.children.push(Box::new(title_menu) as Box<dyn View>);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    fn toggle_search_menu(
        &mut self,
        rect: Rectangle,
        enable: Option<bool>,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(index) = locate_by_id(self, ViewId::SearchMenu) {
            if let Some(true) = enable {
                return;
            }

            rq.add(RenderData::expose(
                *self.child(index).rect(),
                UpdateMode::Gui,
            ));
            self.children.remove(index);
        } else {
            if let Some(false) = enable {
                return;
            }
            let entries = vec![EntryKind::CheckBox(
                "Fuzzy".to_string(),
                EntryId::ToggleFuzzy,
                self.fuzzy,
            )];
            let search_menu = Menu::new(
                rect,
                ViewId::SearchMenu,
                MenuKind::Contextual,
                entries,
                context,
            );
            rq.add(RenderData::new(
                search_menu.id(),
                *search_menu.rect(),
                UpdateMode::Gui,
            ));
            self.children.push(Box::new(search_menu) as Box<dyn View>);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    fn toggle_search_target_menu(
        &mut self,
        rect: Rectangle,
        enable: Option<bool>,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(index) = locate_by_id(self, ViewId::SearchTargetMenu) {
            if let Some(true) = enable {
                return;
            }

            rq.add(RenderData::expose(
                *self.child(index).rect(),
                UpdateMode::Gui,
            ));
            self.children.remove(index);
        } else {
            if let Some(false) = enable {
                return;
            }
            let loaded = context.dictionaries.current();
            let mut choices = loaded
                .by_id
                .iter()
                .map(|(id, entry)| (id, entry.label.as_str()))
                .collect::<Vec<_>>();
            choices.sort_by(|left, right| left.1.cmp(right.1));
            let mut entries = choices
                .into_iter()
                .map(|(id, label)| {
                    EntryKind::RadioButton(
                        label.to_owned(),
                        EntryId::SetSearchTarget(Some(id.clone())),
                        self.target.as_ref() == Some(id),
                    )
                })
                .collect::<Vec<EntryKind>>();
            if !entries.is_empty() {
                entries.push(EntryKind::Separator);
            }
            entries.push(EntryKind::RadioButton(
                fl!("dictionary-all").to_string(),
                EntryId::SetSearchTarget(None),
                self.target.is_none(),
            ));
            let search_target_menu = Menu::new(
                rect,
                ViewId::SearchTargetMenu,
                MenuKind::DropDown,
                entries,
                context,
            );
            rq.add(RenderData::new(
                search_target_menu.id(),
                *search_target_menu.rect(),
                UpdateMode::Gui,
            ));
            self.children
                .push(Box::new(search_target_menu) as Box<dyn View>);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context)))]
    fn toggle_keyboard(
        &mut self,
        enable: bool,
        id: Option<ViewId>,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(index) = locate::<ToggleableKeyboard>(self) {
            if enable {
                return;
            }

            let keyboard = self.children[index]
                .downcast_mut::<ToggleableKeyboard>()
                .expect("locate returned a non-ToggleableKeyboard view");
            keyboard.set_visible(false, hub, rq, context);
            self.children.remove(index);
        } else {
            if !enable {
                return;
            }

            let index = locate::<BottomBar>(self).unwrap() + 1;
            let mut keyboard = ToggleableKeyboard::new(self.rect, false);
            keyboard.set_number_mode(id == Some(ViewId::GoToPageInput));
            self.children
                .insert(index, Box::new(keyboard) as Box<dyn View>);

            let keyboard = self.children[index]
                .downcast_mut::<ToggleableKeyboard>()
                .expect("just inserted a ToggleableKeyboard view");
            keyboard.set_visible(true, hub, rq, context);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context)))]
    fn toggle_edit_languages(
        &mut self,
        enable: Option<bool>,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(index) = locate_by_id(self, ViewId::EditLanguages) {
            if let Some(true) = enable {
                return;
            }

            rq.add(RenderData::expose(
                *self.child(index).rect(),
                UpdateMode::Gui,
            ));
            self.children.remove(index);

            if self
                .focus
                .map(|focus_id| focus_id == ViewId::EditLanguagesInput)
                .unwrap_or(false)
            {
                self.toggle_keyboard(false, None, hub, rq, context);
            }
        } else {
            if let Some(false) = enable {
                return;
            }

            let mut edit_languages = NamedInput::new(
                fl!("dictionary-languages").to_string(),
                ViewId::EditLanguages,
                ViewId::EditLanguagesInput,
                16,
                context,
            );
            if let Some(id) = self.target.as_ref()
                && let Some(entry) = context.dictionaries.current().by_id.get(id)
            {
                let langs = effective_languages(id, entry, &context.settings.dictionary.languages);
                if !langs.is_empty() {
                    edit_languages.set_text(&langs.join(", "), &mut RenderQueue::new(), context);
                }
            }

            rq.add(RenderData::new(
                edit_languages.id(),
                *edit_languages.rect(),
                UpdateMode::Gui,
            ));
            hub.send((Event::Focus(Some(ViewId::EditLanguagesInput))).into())
                .ok();

            self.children
                .push(Box::new(edit_languages) as Box<dyn View>);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    async fn reseed(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        if let Some(top_bar) = self.child_mut(0).downcast_mut::<TopBar>() {
            top_bar.reseed(rq, context).await;
        }

        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, rq, context), fields(dir = ?dir))
    )]
    fn go_to_neighbor(&mut self, dir: CycleDir, rq: &mut RenderQueue, context: &AppContext) {
        let location = match dir {
            CycleDir::Previous => Location::Previous(self.location),
            CycleDir::Next => Location::Next(self.location),
        };
        if let Some(image) = self.children[4].downcast_mut::<Image>() {
            if let Some((pixmap, loc)) =
                self.doc
                    .pixmap(location, 1.0, context.device.color_samples())
            {
                image.update(pixmap, rq);
                self.location = loc;
            }
        }
        if let Some(bottom_bar) = self.children[6].downcast_mut::<BottomBar>() {
            bottom_bar.update_icons(
                self.doc
                    .resolve_location(Location::Previous(self.location))
                    .is_some(),
                self.doc
                    .resolve_location(Location::Next(self.location))
                    .is_some(),
                rq,
            );
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn define(&mut self, text: Option<&str>, rq: &mut RenderQueue, context: &mut AppContext) {
        if let Some(query) = text {
            self.query = query.to_string();
            if let Some(search_bar) = self.children[2].downcast_mut::<SearchBar>() {
                search_bar.set_text(query, rq, context);
            }
        }
        let content = query_to_content(
            &self.query,
            &self.language,
            self.fuzzy,
            self.target.as_ref(),
            context,
        )
        .await;
        self.show(content, rq, context);
    }

    /// Shows `content` from its first page.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn show(&mut self, content: String, rq: &mut RenderQueue, context: &mut AppContext) {
        self.doc.update(&content);
        self.content = content;
        if let Some(image) = self.children[4].downcast_mut::<Image>() {
            if let Some((pixmap, loc)) =
                self.doc
                    .pixmap(Location::Exact(0), 1.0, context.device.color_samples())
            {
                image.update(pixmap, rq);
                self.location = loc;
            }
        }
        if let Some(bottom_bar) = self.children[6].downcast_mut::<BottomBar>() {
            bottom_bar.update_icons(
                false,
                self.doc
                    .resolve_location(Location::Next(self.location))
                    .is_some(),
                rq,
            );
        }
    }

    /// Looks the current word up again. The page changes only when the result
    /// does, because dictionaries are also reloaded while somebody reads.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn refresh(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        if self.query.is_empty() {
            return;
        }
        let content = query_to_content(
            &self.query,
            &self.language,
            self.fuzzy,
            self.target.as_ref(),
            context,
        )
        .await;
        if content != self.content {
            self.show(content, rq, context);
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(pt = ?pt)))]
    fn underlying_word(&mut self, pt: Point, dpi: u16) -> Option<String> {
        let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (_, big_thickness) = halves(thickness);
        let offset = pt!(
            self.rect.min.x,
            self.rect.min.y + 2 * small_height + big_thickness
        );

        if let Some((words, _)) = self.doc.words(Location::Exact(self.location)) {
            for word in words {
                let rect = word.rect.to_rect() + offset;
                if rect.includes(pt) {
                    return Some(word.text);
                }
            }
        }

        None
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context), fields(pt = ?pt)))]
    async fn follow_link(&mut self, pt: Point, rq: &mut RenderQueue, context: &mut AppContext) {
        let dpi = context.device.dpi();
        let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (_, big_thickness) = halves(thickness);
        let offset = pt!(
            self.rect.min.x,
            self.rect.min.y + 2 * small_height + big_thickness
        );

        if let Some((links, _)) = self.doc.links(Location::Exact(self.location)) {
            for link in links {
                let rect = link.rect.to_rect() + offset;
                if rect.includes(pt) && link.text.starts_with('?') {
                    self.define(Some(&link.text[1..]), rq, context).await;
                    return;
                }
            }
        }

        let half_width = self.rect.width() as i32 / 2;
        if pt.x - offset.x < half_width {
            self.go_to_neighbor(CycleDir::Previous, rq, context);
        } else {
            self.go_to_neighbor(CycleDir::Next, rq, context);
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for Dictionary {}

#[async_trait::async_trait(?Send)]
impl View for Dictionary {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, _bus, rq, context), fields(event = ?evt
    ), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        _bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        match *evt {
            Event::Define(ref query) => {
                self.define(Some(query), rq, context).await;
                true
            }
            Event::Submit(ViewId::DictionarySearchInput, ref text) => {
                if !text.is_empty() {
                    self.toggle_keyboard(false, None, hub, rq, context);
                    self.define(Some(text), rq, context).await;
                }
                true
            }
            Event::Page(dir) => {
                self.go_to_neighbor(dir, rq, context);
                true
            }
            Event::Gesture(GestureEvent::Swipe { dir, start, .. }) if self.rect.includes(start) => {
                match dir {
                    Dir::West => self.go_to_neighbor(CycleDir::Next, rq, context),
                    Dir::East => self.go_to_neighbor(CycleDir::Previous, rq, context),
                    _ => (),
                }
                true
            }
            Event::Device(DeviceEvent::Button {
                code,
                status: ButtonStatus::Released,
                ..
            }) => {
                let cd = match code {
                    ButtonCode::Backward => Some(CycleDir::Previous),
                    ButtonCode::Forward => Some(CycleDir::Next),
                    _ => None,
                };
                if let Some(cd) = cd {
                    let loc = self.location;
                    self.go_to_neighbor(cd, rq, context);
                    if self.location == loc {
                        hub.send((Event::Back).into()).ok();
                    }
                }
                true
            }
            Event::Gesture(GestureEvent::Tap(center)) if self.rect.includes(center) => {
                self.follow_link(center, rq, context).await;
                true
            }
            Event::Gesture(GestureEvent::HoldFingerLong(pt, _)) => {
                if let Some(text) = self.underlying_word(pt, context.device.dpi()) {
                    let query = text
                        .trim_matches(|c: char| !c.is_alphanumeric())
                        .to_string();
                    self.define(Some(&query), rq, context).await;
                }
                true
            }
            Event::Select(EntryId::SetSearchTarget(ref target)) => {
                if *target != self.target {
                    self.target = target.clone();
                    let name = target_label(context, self.target.as_ref());
                    if let Some(bottom_bar) = self.children[6].downcast_mut::<BottomBar>() {
                        bottom_bar.update_name(&name, rq);
                    }
                    if !self.query.is_empty() {
                        self.define(None, rq, context).await;
                    }
                }
                true
            }
            Event::Select(EntryId::ToggleFuzzy) => {
                self.fuzzy = !self.fuzzy;
                if !self.query.is_empty() {
                    self.define(None, rq, context).await;
                }
                true
            }
            Event::ReloadDictionaries => {
                if let Some(id) = &self.target {
                    let loaded = context.dictionaries.current();
                    if !loaded.contains(id) {
                        self.target = None;
                    } else if !loaded.by_id.contains_key(id) {
                        return true;
                    }
                }
                let name = target_label(context, self.target.as_ref());
                if let Some(bottom_bar) = self.child_mut(6).downcast_mut::<BottomBar>() {
                    bottom_bar.update_name(&name, rq);
                }
                self.refresh(rq, context).await;
                true
            }
            Event::EditLanguages => {
                if self.target.is_some() {
                    self.toggle_edit_languages(None, hub, rq, context);
                }
                true
            }
            Event::Submit(ViewId::EditLanguagesInput, ref text) => {
                if let Some(id) = self.target.clone()
                    && context.dictionaries.current().by_id.contains_key(&id)
                {
                    set_languages(context, &id, text);
                    if !self.query.is_empty() {
                        self.define(None, rq, context).await;
                    }
                }
                true
            }
            Event::Close(ViewId::EditLanguages) => {
                self.toggle_keyboard(false, None, hub, rq, context);
                false
            }
            Event::Close(ViewId::SearchBar) => {
                hub.send((Event::Back).into()).ok();
                true
            }
            Event::Focus(v) => {
                self.focus = v;
                if v.is_some() {
                    self.toggle_keyboard(true, v, hub, rq, context);
                }
                true
            }
            Event::ToggleNear(ViewId::TitleMenu, rect) => {
                self.toggle_title_menu(rect, None, rq, context);
                true
            }
            Event::ToggleNear(ViewId::SearchMenu, rect) => {
                self.toggle_search_menu(rect, None, rq, context);
                true
            }
            Event::ToggleNear(ViewId::SearchTargetMenu, rect) => {
                self.toggle_search_target_menu(rect, None, rq, context);
                true
            }
            Event::ToggleNear(ViewId::MainMenu, rect) => {
                toggle_main_menu(self, rect, None, rq, context).await;
                true
            }
            Event::ToggleNear(ViewId::BatteryMenu, rect) => {
                toggle_battery_menu(self, rect, None, rq, context).await;
                true
            }
            Event::ToggleNear(ViewId::ClockMenu, rect) => {
                toggle_clock_menu(self, rect, None, rq, context);
                true
            }
            Event::Reseed => {
                self.reseed(rq, context).await;
                true
            }
            Event::Gesture(GestureEvent::Cross(_)) => {
                hub.send((Event::Back).into()).ok();
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _context, _rect), fields(rect = ?_rect
    )))]
    fn render(&self, _context: &mut AppContext, _rect: Rectangle) {}

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context), fields(rect = ?rect
    )))]
    fn resize(
        &mut self,
        rect: Rectangle,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        let dpi = context.device.dpi();
        let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;
        let thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (small_thickness, big_thickness) = halves(thickness);

        self.children[0].resize(
            rect![
                rect.min.x,
                rect.min.y,
                rect.max.x,
                rect.min.y + small_height - small_thickness
            ],
            hub,
            rq,
            context,
        );

        self.children[1].resize(
            rect![
                rect.min.x,
                rect.min.y + small_height - small_thickness,
                rect.max.x,
                rect.min.y + small_height + big_thickness
            ],
            hub,
            rq,
            context,
        );

        self.children[2].resize(
            rect![
                rect.min.x,
                rect.min.y + small_height + big_thickness,
                rect.max.x,
                rect.min.y + 2 * small_height - small_thickness
            ],
            hub,
            rq,
            context,
        );

        self.children[3].resize(
            rect![
                rect.min.x,
                rect.min.y + 2 * small_height - small_thickness,
                rect.max.x,
                rect.min.y + 2 * small_height + big_thickness
            ],
            hub,
            rq,
            context,
        );

        let image_rect = rect![
            rect.min.x,
            rect.min.y + 2 * small_height + big_thickness,
            rect.max.x,
            rect.max.y - small_height - small_thickness
        ];
        self.doc.layout(
            image_rect.width(),
            image_rect.height(),
            context.settings.dictionary.font_size,
            dpi,
        );
        if let Some(image) = self.children[4].downcast_mut::<Image>() {
            if let Some((pixmap, loc)) = self.doc.pixmap(
                Location::Exact(self.location),
                1.0,
                context.device.color_samples(),
            ) {
                image.update(pixmap, &mut RenderQueue::new());
                self.location = loc;
            }
        }
        self.children[4].resize(image_rect, hub, rq, context);

        self.children[5].resize(
            rect![
                rect.min.x,
                rect.max.y - small_height - small_thickness,
                rect.max.x,
                rect.max.y - small_height + big_thickness
            ],
            hub,
            rq,
            context,
        );

        self.children[6].resize(
            rect![
                rect.min.x,
                rect.max.y - small_height + big_thickness,
                rect.max.x,
                rect.max.y
            ],
            hub,
            rq,
            context,
        );
        if let Some(bottom_bar) = self.children[6].downcast_mut::<BottomBar>() {
            bottom_bar.update_icons(
                self.doc
                    .resolve_location(Location::Previous(self.location))
                    .is_some(),
                self.doc
                    .resolve_location(Location::Next(self.location))
                    .is_some(),
                &mut RenderQueue::new(),
            );
        }
        let mut index = 7;
        if let Some(keyboard_index) = locate::<ToggleableKeyboard>(self) {
            self.children[keyboard_index].resize(rect, hub, rq, context);
            index = keyboard_index + 1;
        }

        for i in index..self.children.len() {
            self.children[i].resize(rect, hub, rq, context);
        }

        self.rect = rect;
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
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
    use super::{
        Dictionary, effective_languages, preselected_target, query_to_content, set_languages,
        should_search,
    };
    use crate::context::test_helpers::{
        create_test_context, load_dictionaries_at, seed_dictionary,
    };
    use crate::device::AppContext;
    use crate::dictionary::{DictionaryId, SourceId};
    use crate::fl;
    use crate::view::{Bus, Event, RenderQueue, View};
    use std::collections::BTreeMap;

    fn source_id(source: SourceId, key: &str) -> DictionaryId {
        DictionaryId::Source {
            source,
            key: key.to_owned(),
        }
    }

    fn overrides(entries: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        entries
            .iter()
            .map(|(label, langs)| {
                (
                    (*label).to_owned(),
                    langs.iter().map(|lang| (*lang).to_owned()).collect(),
                )
            })
            .collect()
    }

    fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    #[test]
    fn dictionaries_are_searched_by_book_language() {
        assert!(should_search("en-GB", &languages(&["eng"])));
        assert!(!should_search("en-GB", &languages(&["deu"])));
        assert!(should_search("", &languages(&["deu"])));
        assert!(should_search("en-GB", &[]));
    }

    #[test]
    fn preselects_the_only_dictionary_with_the_book_language() {
        let english = source_id(SourceId::ReaderDictMonolingual, "eng");
        let german = source_id(SourceId::ReaderDictMonolingual, "deu");
        let manual = DictionaryId::Manual {
            path: "custom/fr".to_owned(),
        };
        let english_languages = languages(&["eng"]);
        let german_languages = languages(&["deu"]);
        let dictionaries: [(&DictionaryId, &[String]); 3] = [
            (&german, &german_languages),
            (&english, &english_languages),
            (&manual, &[]),
        ];
        assert_eq!(
            preselected_target(dictionaries.into_iter(), "en-GB"),
            Some(english.clone())
        );
        assert_eq!(preselected_target(dictionaries.into_iter(), "fr"), None);
        assert_eq!(
            preselected_target(dictionaries.into_iter().take(1), "en-GB"),
            Some(german.clone()),
            "the only installed dictionary is preselected"
        );
    }

    #[tokio::test]
    async fn languages_set_by_hand_win_until_cleared() {
        let (mut context, _dir, _english, german) = loaded_context().await;

        set_languages(&mut context, &german, "en, fr");
        let content = query_to_content("foo", "en-GB", false, None, &mut context).await;
        assert!(content.contains("GERMAN!!!!"), "{content}");
        let content = query_to_content("foo", "de", false, None, &mut context).await;
        assert!(!content.contains("GERMAN!!!!"), "{content}");

        set_languages(&mut context, &german, " , ");
        let content = query_to_content("foo", "de", false, None, &mut context).await;
        assert!(content.contains("GERMAN!!!!"), "{content}");
        assert!(context.settings.dictionary.languages.is_empty());
    }

    #[tokio::test]
    async fn languages_set_by_hand_survive_a_renamed_dictionary() {
        let (mut context, _dir, _english, german) = loaded_context().await;
        set_languages(&mut context, &german, "fr");

        let mut entry = context.dictionaries.current().by_id[&german].clone();
        entry.name = "Test Dict ver. 2".to_owned();
        entry.label = "Test Dict ver. 2".to_owned();

        assert_eq!(
            effective_languages(&german, &entry, &context.settings.dictionary.languages),
            ["fr"]
        );
    }

    #[tokio::test]
    async fn languages_saved_by_name_are_kept_by_other_dictionaries_with_the_same_name() {
        let (mut context, _dir, english, german) = loaded_context().await;
        let name = context.dictionaries.current().by_id[&english].name.clone();
        assert_eq!(context.dictionaries.current().by_id[&german].name, name);
        context.settings.dictionary.languages = overrides(&[(&name, &["fr"])]);
        let loaded = context.dictionaries.current();
        assert_eq!(
            effective_languages(
                &german,
                &loaded.by_id[&german],
                &context.settings.dictionary.languages
            ),
            ["fr"]
        );

        set_languages(&mut context, &german, "it");

        let loaded = context.dictionaries.current();
        let set_by_hand = &context.settings.dictionary.languages;
        assert_eq!(
            effective_languages(&english, &loaded.by_id[&english], set_by_hand),
            ["fr"]
        );
        assert_eq!(
            effective_languages(&german, &loaded.by_id[&german], set_by_hand),
            ["it"]
        );
        assert_eq!(
            set_by_hand,
            &overrides(&[
                ("reader-dict-monolingual:deu", &["it"]),
                ("reader-dict-monolingual:eng", &["fr"]),
            ])
        );
    }

    #[tokio::test]
    async fn clearing_languages_saved_by_name_keeps_the_other_dictionary_languages() {
        let (mut context, _dir, english, german) = loaded_context().await;
        let name = context.dictionaries.current().by_id[&english].name.clone();
        context.settings.dictionary.languages = overrides(&[(&name, &["fr"])]);

        set_languages(&mut context, &german, "");

        let loaded = context.dictionaries.current();
        let set_by_hand = &context.settings.dictionary.languages;
        assert_eq!(
            effective_languages(&english, &loaded.by_id[&english], set_by_hand),
            ["fr"]
        );
        assert_eq!(
            effective_languages(&german, &loaded.by_id[&german], set_by_hand),
            ["deu"]
        );
        assert_eq!(
            set_by_hand,
            &overrides(&[("reader-dict-monolingual:eng", &["fr"])])
        );
    }

    #[tokio::test]
    async fn reload_drops_a_selected_dictionary_that_is_gone() {
        let (mut context, dir, english, _german) = loaded_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        let mut view = Dictionary::new(
            crate::geom::Rectangle::from(context.display.dims),
            "",
            "en-GB",
            &hub,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(view.target, Some(english));

        load_dictionaries_at(&mut context, dir.path().join("elsewhere")).await;
        let mut bus = Bus::new();
        assert!(
            view.handle_event(
                &Event::ReloadDictionaries,
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert_eq!(view.target, None);
    }

    #[tokio::test]
    async fn reload_keeps_a_selected_dictionary_waiting_for_indexing() {
        let (mut context, dir, english, _german) = loaded_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut view = view_showing("foo", &hub, &mut bus, &mut rq, &mut context).await;
        assert_eq!(view.target, Some(english.clone()));
        let old_text = view.content.clone();
        assert!(old_text.contains("ENGLISH!!!"), "{old_text}");

        let index = dir.path().join("dictionaries/reader-dict/eng/eng.index");
        let mut bytes = tokio::fs::read(&index).await.expect("read index");
        bytes.push(0);
        tokio::fs::write(&index, bytes).await.expect("change index");
        load_dictionaries_at(&mut context, dir.path().join("dictionaries")).await;
        assert!(context.dictionaries.current().contains(&english));
        assert!(!context.dictionaries.current().by_id.contains_key(&english));

        let mut rq = RenderQueue::new();
        view.handle_event(
            &Event::ReloadDictionaries,
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(view.target, Some(english));
        assert_eq!(view.content, old_text);
        assert!(rq.is_empty());
    }

    #[tokio::test]
    async fn reload_refreshes_the_definition_of_an_updated_dictionary() {
        let (mut context, dir, english, _german) = loaded_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut view = view_showing("foo", &hub, &mut bus, &mut rq, &mut context).await;
        assert_eq!(view.target, Some(english));
        assert!(view.content.contains("ENGLISH!!!"), "{}", view.content);

        let content = dir.path().join("dictionaries/reader-dict/eng/eng.dict");
        let mut bytes = tokio::fs::read(&content).await.expect("read dict");
        bytes[432..442].copy_from_slice(b"UPDATED!!!");
        tokio::fs::write(&content, bytes)
            .await
            .expect("change dict");
        load_dictionaries_at(&mut context, dir.path().join("dictionaries")).await;

        view.handle_event(
            &Event::ReloadDictionaries,
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert!(view.content.contains("UPDATED!!!"), "{}", view.content);
        assert!(!view.content.contains("ENGLISH!!!"), "{}", view.content);
    }

    #[tokio::test]
    async fn reload_with_unchanged_dictionaries_keeps_the_page_and_render_queue() {
        let (mut context, _dir, english, _german) = loaded_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut view = view_showing("foo", &hub, &mut bus, &mut rq, &mut context).await;
        assert_eq!(view.target, Some(english));
        view.location = 7;
        let mut rq = RenderQueue::new();
        view.handle_event(
            &Event::ReloadDictionaries,
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(view.location, 7);
        assert!(rq.is_empty());
    }

    /// Opens the lookup screen for a book in English and shows `word`.
    async fn view_showing(
        word: &str,
        hub: &crate::view::Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> Dictionary {
        let mut view = Dictionary::new(
            crate::geom::Rectangle::from(context.display.dims),
            word,
            "en-GB",
            hub,
            rq,
            context,
        )
        .await;
        view.doc.load_fonts_from(
            std::env::var("TEST_ROOT_DIR")
                .expect("TEST_ROOT_DIR must be set for dictionary view tests")
                .into(),
        );
        view.handle_event(&Event::Define(word.to_owned()), hub, bus, rq, context)
            .await;
        view
    }

    async fn loaded_context() -> (AppContext, tempfile::TempDir, DictionaryId, DictionaryId) {
        let mut context = create_test_context().await;
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("dictionaries");
        tokio::fs::create_dir_all(&root)
            .await
            .expect("dictionaries dir");
        seed_dictionary(&context, &root, "reader-dict/eng/eng", 1).await;
        seed_dictionary(&context, &root, "reader-dict/deu/deu", 2).await;
        load_dictionaries_at(&mut context, root).await;
        let english = source_id(SourceId::ReaderDictMonolingual, "eng");
        let german = source_id(SourceId::ReaderDictMonolingual, "deu");
        (context, dir, english, german)
    }

    async fn paid_context(relative: &str) -> (AppContext, tempfile::TempDir, DictionaryId) {
        let mut context = create_test_context().await;
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("dictionaries");
        tokio::fs::create_dir_all(&root)
            .await
            .expect("dictionaries dir");
        seed_dictionary(&context, &root, relative, 1).await;
        load_dictionaries_at(&mut context, root).await;
        let key = relative
            .strip_prefix("reader-dict-paid/")
            .and_then(|rest| rest.split_once('/'))
            .map(|(key, _)| key)
            .expect("paid dictionary key");
        (context, dir, source_id(SourceId::ReaderDictPaid, key))
    }

    #[tokio::test]
    async fn bilingual_dictionary_is_searched_for_its_source_language_only() {
        let (mut context, _dir, _id) = paid_context("reader-dict-paid/es-fr/es-fr").await;
        let spanish = query_to_content("foo", "es", false, None, &mut context).await;
        assert!(spanish.contains("GERMAN!!!!"), "{spanish}");
        let french = query_to_content("foo", "fr", false, None, &mut context).await;
        assert!(!french.contains("GERMAN!!!!"), "{french}");
    }

    #[tokio::test]
    async fn universal_dictionary_is_searched_for_every_book_language() {
        let (mut context, _dir, id) = paid_context("reader-dict-paid/all-fr/all-fr").await;
        let spanish = query_to_content("foo", "es", false, None, &mut context).await;
        assert!(spanish.contains("GERMAN!!!!"), "{spanish}");
        assert!(
            context.dictionaries.current().by_id[&id]
                .languages
                .is_empty()
        );
    }

    #[tokio::test]
    async fn target_search_returns_only_selected_dictionary() {
        let (mut context, _dir, english, _german) = loaded_context().await;
        let content = query_to_content("foo", "en-GB", false, Some(&english), &mut context).await;
        assert!(
            content.contains("ENGLISH!!!"),
            "selected dictionary entry missing: {content}"
        );
        assert!(
            !content.contains("GERMAN!!!!"),
            "picking a target must search only that dictionary: {content}"
        );
        assert_eq!(
            content.matches("<h2 class=\"headword\">foo</h2>").count(),
            1,
            "expected one result: {content}"
        );
    }

    #[tokio::test]
    async fn all_search_includes_both_dictionary_labels() {
        let (mut context, _dir, english, german) = loaded_context().await;
        let english_label = context.dictionaries.current().by_id[&english].label.clone();
        let german_label = context.dictionaries.current().by_id[&german].label.clone();
        assert_ne!(english_label, german_label);
        let content = query_to_content("foo", "", false, None, &mut context).await;
        assert!(
            content.contains(&english_label)
                && content.contains(&german_label)
                && content.contains("ENGLISH!!!")
                && content.contains("GERMAN!!!!"),
            "All must search both dictionaries: {content}"
        );
    }

    #[tokio::test]
    async fn all_search_skips_german_dictionary_for_english_book() {
        let (mut context, _dir, _english, _german) = loaded_context().await;
        let content = query_to_content("foo", "en-GB", false, None, &mut context).await;
        assert!(
            content.contains("ENGLISH!!!") && !content.contains("GERMAN!!!!"),
            "German dictionary must be skipped for an English book: {content}"
        );
    }

    #[tokio::test]
    async fn empty_lookup_points_to_companion() {
        let mut context = crate::context::test_helpers::create_test_context().await;
        let content = query_to_content("word", "", false, None, &mut context).await;
        assert_eq!(
            content,
            format!("<p class=\"info\">{}</p>", fl!("dictionary-install-hint"))
        );
    }
}
