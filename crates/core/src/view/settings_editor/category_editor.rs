use crate::color::{BLACK, WHITE};
use crate::context::DICTIONARIES_DIRNAME;
use crate::device::AppContext;
use crate::device::{DeviceIdentity as _, DevicePaths as _};
use crate::dictionary::{MonolingualDictionaryService, dictionary_label};
use crate::fl;
use crate::framebuffer::UpdateMode;
use crate::geom::{CycleDir, Rectangle, halves};
use crate::settings::{LibrarySettings, Settings};
use crate::unit::scale_by_dpi;
use crate::view::common::locate_by_id;
use crate::view::dialog::Dialog;
use crate::view::filler::Filler;
use crate::view::menu::{Menu, MenuKind};
use crate::view::toggleable_keyboard::ToggleableKeyboard;
use crate::view::{
    Bus, EntryId, EntryKind, Event, Hub, ID_FEEDER, Id, NotificationEvent, RenderData, RenderQueue,
    SMALL_BAR_HEIGHT, THICKNESS_MEDIUM, View, ViewId,
};

use super::bottom_bar::{BottomBarVariant, SettingsEditorBottomBar};
use super::category::Category;
use super::library_editor::LibraryEditor;
use super::refresh_rate_by_kind_editor::RefreshRateByKindEditor;
use super::setting_row::SettingRow;
use super::setting_value::SettingsEvent;
use std::path::PathBuf;
use tracing::Instrument;

/// A view for editing category-specific settings.
///
/// The `CategoryEditor` manages the UI for editing settings within a specific category
/// (e.g., Libraries, Intermissions, etc.). It displays setting rows, handles user interactions,
/// and manages child views such as keyboards and input fields.
///
/// All settings changes are applied immediately to `context.settings`, providing instant
/// feedback without requiring explicit validation.
///
/// # Fields
///
/// * `id` - Unique identifier for this view
/// * `rect` - The rectangular area occupied by this view
/// * `children` - Child views managed by this editor. The structure is:
///   1. Content background filler (index 0)
///   2. Setting rows (indices from `first_row_index` onwards)
///   3. BottomSeparator (variable index, always present)
///   4. BottomBar (variable index, always present)
///   5. ToggleableKeyboard (at index `keyboard_index`)
///   6. Plus optional overlay views like LibraryEditor and NamedInput fields
/// * `category` - The settings category being edited
/// * `content_rect` - The rectangular area where setting rows are displayed
/// * `row_height` - The height of each setting row
/// * `focus` - Currently focused child view, if any
/// * `first_row_index` - Index in the children vector where setting rows begin (after structural elements)
/// * `separator_index` - Index of the bottom separator child view, always `first_row_index + rows_on_page`
/// * `keyboard_index` - Index of the keyboard child view, always `separator_index + 2` (sep + bar)
/// * `current_page` - The zero-based index of the currently displayed page of rows
/// * `pages_count` - Total number of pages required to display all setting rows
pub struct CategoryEditor {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    category: Category,
    content_rect: Rectangle,
    row_height: i32,
    focus: Option<ViewId>,
    first_row_index: usize,
    separator_index: usize,
    keyboard_index: usize,
    current_page: usize,
    pages_count: usize,
    dict_service: Option<MonolingualDictionaryService>,
    dictionary_download_job: Option<crate::runtime::Job>,
}

impl CategoryEditor {
    pub async fn new(
        rect: Rectangle,
        category: Category,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> CategoryEditor {
        let dict_service = if category == Category::Dictionaries {
            match MonolingualDictionaryService::new(
                &context.database,
                context.device.data_path(DICTIONARIES_DIRNAME).as_path(),
            ) {
                Ok(service) => Some(service),
                Err(e) => {
                    tracing::warn!(error = %e, "Failed to create MonolingualDictionaryService");
                    None
                }
            }
        } else {
            None
        };

        Self::with_dict_service(rect, category, dict_service, rq, context).await
    }

    async fn with_dict_service(
        rect: Rectangle,
        category: Category,
        dict_service: Option<MonolingualDictionaryService>,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> CategoryEditor {
        let id = ID_FEEDER.next();
        let mut children = Vec::new();

        let (bar_height, separator_top_half, separator_bottom_half) =
            Self::calculate_dimensions(context.device.dpi());

        let content_rect = rect![
            rect.min.x,
            rect.min.y,
            rect.max.x,
            rect.max.y - bar_height - separator_top_half
        ];

        let background = Filler::new(content_rect, WHITE);
        children.push(Box::new(background) as Box<dyn View>);

        let first_row_index = children.len();

        let row_height = scale_by_dpi(SMALL_BAR_HEIGHT, context.device.dpi()) as i32;

        children.push(Self::build_bottom_separator(
            rect,
            bar_height,
            separator_top_half,
            separator_bottom_half,
        ));

        children.push(Self::build_pagination_bar(
            rect,
            bar_height,
            separator_bottom_half,
            category,
            false,
            false,
        ));

        let keyboard = ToggleableKeyboard::new(rect, true);
        children.push(Box::new(keyboard) as Box<dyn View>);

        let separator_index = first_row_index;
        let keyboard_index = children.len() - 1;

        let mut editor = CategoryEditor {
            id,
            rect,
            children,
            category,
            content_rect,
            row_height,
            focus: None,
            first_row_index,
            separator_index,
            keyboard_index,
            current_page: 0,
            pages_count: 1,
            dict_service,
            dictionary_download_job: None,
        };

        editor.update_rows_list(rq, context).await;

        editor
    }

    pub fn category(&self) -> Category {
        self.category
    }

    #[inline]
    fn calculate_dimensions(dpi: u16) -> (i32, i32, i32) {
        let small_height = scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32;

        let separator_thickness = scale_by_dpi(THICKNESS_MEDIUM, dpi) as i32;
        let (separator_top_half, separator_bottom_half) = halves(separator_thickness);
        let bar_height = small_height;

        (bar_height, separator_top_half, separator_bottom_half)
    }

    #[inline]
    fn build_setting_row(
        kind: Box<dyn super::kinds::SettingKind>,
        row_rect: Rectangle,
        settings: &Settings,
        fonts: &mut crate::font::Fonts,
        dpi: u16,
        install_dir: &std::path::Path,
    ) -> Box<dyn View> {
        let setting_row = SettingRow::new(kind, row_rect, settings, fonts, dpi, install_dir);
        Box::new(setting_row) as Box<dyn View>
    }

    #[inline]
    fn build_bottom_separator(
        rect: Rectangle,
        bar_height: i32,
        separator_top_half: i32,
        separator_bottom_half: i32,
    ) -> Box<dyn View> {
        let separator = Filler::new(
            rect![
                rect.min.x,
                rect.max.y - bar_height - separator_top_half,
                rect.max.x,
                rect.max.y - bar_height + separator_bottom_half
            ],
            BLACK,
        );
        Box::new(separator) as Box<dyn View>
    }

    #[inline]
    fn build_pagination_bar(
        rect: Rectangle,
        bar_height: i32,
        separator_bottom_half: i32,
        category: Category,
        prev_enabled: bool,
        next_enabled: bool,
    ) -> Box<dyn View> {
        let bottom_bar_rect = rect![
            rect.min.x,
            rect.max.y - bar_height + separator_bottom_half,
            rect.max.x,
            rect.max.y
        ];

        match category {
            Category::Libraries => Box::new(SettingsEditorBottomBar::new(
                bottom_bar_rect,
                BottomBarVariant::PaginationWithButton {
                    prev_enabled,
                    next_enabled,
                    center_event: Event::AddLibrary,
                    center_icon: "plus",
                },
            )),
            _ => Box::new(SettingsEditorBottomBar::new(
                bottom_bar_rect,
                BottomBarVariant::Pagination {
                    prev_enabled,
                    next_enabled,
                },
            )),
        }
    }

    /// Rebuilds the visible setting rows for the current page and refreshes the
    /// bottom navigation bar to reflect the new pagination state.
    ///
    /// The children vector always has the following fixed tail (3 items):
    /// `[..rows.., separator, bottom_bar, keyboard]`. This method drains the
    /// row slice, computes how many rows fit in `content_rect` at `row_height`,
    /// calculates `pages_count`, clamps `current_page` into bounds, inserts the
    /// rows for the current page, and replaces the separator and bottom bar with
    /// freshly-built ones whose prev/next arrows reflect whether adjacent pages
    /// exist. `keyboard_index` is re-synced at the end.
    ///
    /// This is the single mutation point for page state — both `rebuild_library_rows`
    /// and the `Event::Page` handler delegate here.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn update_rows_list(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        self.children
            .drain(self.first_row_index..self.separator_index);

        let available_height = self.content_rect.height() as i32;
        let max_rows = (available_height / self.row_height).max(1) as usize;

        let all_kinds = self
            .category
            .settings(context, self.dict_service.as_ref())
            .await;
        let total_rows = all_kinds.len();

        self.pages_count = total_rows.div_ceil(max_rows).max(1);
        self.current_page = self.current_page.min(self.pages_count - 1);

        let start = self.current_page * max_rows;
        let end = (start + max_rows).min(total_rows);

        let mut current_y = self.content_rect.min.y;
        let mut new_rows: Vec<Box<dyn View>> = Vec::new();

        for kind in all_kinds.into_iter().skip(start).take(end - start) {
            let row_rect = rect![
                self.content_rect.min.x,
                current_y,
                self.content_rect.max.x,
                current_y + self.row_height
            ];
            new_rows.push(Self::build_setting_row(
                kind,
                row_rect,
                &context.settings,
                &mut context.fonts,
                context.device.dpi(),
                &context.device.install_dir(),
            ));
            current_y += self.row_height;
        }

        let rows_len = new_rows.len();
        for (offset, row) in new_rows.into_iter().enumerate() {
            self.children.insert(self.first_row_index + offset, row);
        }

        self.separator_index = self.first_row_index + rows_len;
        let bar_index = self.separator_index + 1;
        self.children.remove(bar_index);
        self.children.remove(self.separator_index);

        let (bar_height, separator_top_half, separator_bottom_half) =
            Self::calculate_dimensions(context.device.dpi());
        let new_sep = Self::build_bottom_separator(
            self.rect,
            bar_height,
            separator_top_half,
            separator_bottom_half,
        );
        self.children.insert(self.separator_index, new_sep);

        let prev_enabled = self.current_page > 0;
        let next_enabled = self.current_page + 1 < self.pages_count;
        let new_bar = Self::build_pagination_bar(
            self.rect,
            bar_height,
            separator_bottom_half,
            self.category,
            prev_enabled,
            next_enabled,
        );
        self.children.insert(self.separator_index + 1, new_bar);

        self.keyboard_index = self.separator_index + 2;

        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
    }

    /// Rebuilds the library rows in the UI after a library is added, removed, or modified.
    ///
    /// Resets to page 0 to avoid stale page state when the library list changes.
    #[inline]
    async fn rebuild_library_rows(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        if self.category != Category::Libraries {
            return;
        }

        self.current_page = 0;
        self.update_rows_list(rq, context).await;
    }

    /// Refreshes the Libraries rows after the library list changed off-screen.
    ///
    /// Closes overlays that act on a row, since their indices are now stale.
    #[inline]
    pub(super) async fn libraries_changed(
        &mut self,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.close_library_overlays(rq, context);
        self.rebuild_library_rows(rq, context).await;
    }

    /// Rebuilds the open refresh-rate editor's rows after the overrides or the global pair changed.
    #[inline]
    pub(super) fn refresh_rates_changed(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        if let Some(editor) = self
            .children
            .iter_mut()
            .find_map(|child| child.downcast_mut::<RefreshRateByKindEditor>())
        {
            editor.rebuild_rows(rq, context);
        }
    }

    /// Closes the library editor and value menu overlays, if open.
    ///
    /// Repaints the whole screen, because an overlay can hold a file chooser that extends past the
    /// category area.
    #[inline]
    fn close_library_overlays(&mut self, rq: &mut RenderQueue, context: &AppContext) {
        let (width, height) = context.device.dims();
        let screen = rect![0, 0, width as i32, height as i32];
        for view_id in [ViewId::LibraryEditor, ViewId::SettingsValueMenu] {
            let Some(index) = locate_by_id(self, view_id) else {
                continue;
            };
            self.children.remove(index);
            rq.add(RenderData::expose(screen, UpdateMode::Gui));
        }
    }

    #[inline]
    fn toggle_keyboard(
        &mut self,
        visible: bool,
        _id: Option<ViewId>,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        let keyboard = self.children[self.keyboard_index]
            .downcast_mut::<ToggleableKeyboard>()
            .expect("keyboard_index points to non-ToggleableKeyboard view");
        keyboard.set_visible(visible, hub, rq, context);
    }

    #[inline]
    fn handle_focus_event(
        &mut self,
        view_id: &Option<ViewId>,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if self.focus != *view_id {
            self.focus = *view_id;
            if view_id.is_some() {
                self.toggle_keyboard(true, *view_id, hub, rq, context);
            } else {
                self.toggle_keyboard(false, None, hub, rq, context);
            }
        }
        true
    }

    #[inline]
    fn handle_submenu_event(
        &mut self,
        rect: &Rectangle,
        entries: &[EntryKind],
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let menu = Menu::new(
            *rect,
            ViewId::SettingsValueMenu,
            MenuKind::Contextual,
            entries.to_vec(),
            context,
        );

        rq.add(RenderData::new(menu.id(), *menu.rect(), UpdateMode::Gui));
        self.children.push(Box::new(menu));

        true
    }

    #[inline]
    async fn handle_delete_library(
        &mut self,
        index: usize,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if index < context.settings.libraries.len() {
            context.settings.libraries.remove(index);
            self.rebuild_library_rows(rq, context).await;
        }

        if let Some(menu_index) = locate_by_id(self, ViewId::SettingsValueMenu) {
            self.children.remove(menu_index);
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }

        true
    }

    /// Handles the `AddLibrary` event by opening a `LibraryEditor` overlay for a new library.
    ///
    /// A `LibrarySettings` with default values is constructed and passed to the editor, but it
    /// is not written to `context.settings.libraries` here. The library is only committed when
    /// the user validates via `Event::UpdateLibrary`. The `LibraryEditor` is pushed to the end
    /// of the children array, after the keyboard, so `keyboard_index` remains valid.
    #[inline]
    fn handle_add_library_event(
        &mut self,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let library = LibrarySettings {
            name: fl!("untitled"),
            path: PathBuf::from("/mnt/onboard"),
            ..Default::default()
        };

        let library_editor = LibraryEditor::new(
            self.rect,
            context.settings.libraries.len(),
            library,
            hub,
            rq,
            context,
        );
        self.children.push(Box::new(library_editor));
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));

        true
    }

    /// Handles the `EditLibrary` event by opening a `LibraryEditor` overlay for the specified library.
    ///
    /// This function creates a `LibraryEditor` view that allows the user to modify an existing
    /// library's settings (name, path, mode, etc.). The editor is pushed as a child view,
    /// creating an overlay on top of the category editor. The `LibraryEditor` is pushed to the
    /// end of the children array, after the keyboard, so `keyboard_index` remains valid.
    #[inline]
    fn handle_edit_library_event(
        &mut self,
        index: usize,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if let Some(library) = context.settings.libraries.get(index).cloned() {
            let library_editor = LibraryEditor::new(self.rect, index, library, hub, rq, context);
            self.children.push(Box::new(library_editor));
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }
        true
    }

    /// Writes a library that an overlay edited, if the list still holds the library it opened for.
    ///
    /// An edit that outlived a list change is dropped, so it cannot overwrite another library.
    /// A `None` original is a new library, which is only accepted as an append.
    #[inline]
    async fn handle_update_library_event(
        &mut self,
        index: usize,
        original: Option<&LibrarySettings>,
        library: &LibrarySettings,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let still_opened = match original {
            Some(original) => context.settings.libraries.get(index) == Some(original),
            None => index == context.settings.libraries.len(),
        };
        if !still_opened {
            return true;
        }

        if index < context.settings.libraries.len() {
            context.settings.libraries[index] = library.clone();
        } else {
            context.settings.libraries.push(library.clone());
        }

        self.rebuild_library_rows(rq, context).await;
        true
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn handle_open_named_input(
        &mut self,
        view_id: ViewId,
        label: String,
        max_chars: usize,
        initial_text: String,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let mut named_input =
            crate::view::named_input::NamedInput::new(label, view_id, view_id, max_chars, context);
        named_input.set_text(&initial_text, rq, context);
        self.children.push(Box::new(named_input));
        hub.send((Event::Focus(Some(view_id))).into()).ok();
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        true
    }

    #[inline]
    fn handle_open_refresh_rate_editor_event(
        &mut self,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let editor = RefreshRateByKindEditor::new(self.rect, hub, rq, context);
        self.children.push(Box::new(editor));
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        true
    }

    /// Starts a [`Job`](crate::runtime::Job) to download and install a dictionary for `lang`.
    ///
    /// Uses `include_etymologies = false` to prefer the smaller no-etymology
    /// variant. Progress is reported via a sticky pinned notification that is
    /// dismissed when the download completes. On completion the job sends
    /// `Event::DictionaryInstallComplete` via the hub so the UI can rebuild
    /// the rows on the main thread.
    ///
    /// If a download is already in progress for `lang` the request is silently
    /// ignored. Starting another language cancels the previous job via
    /// [`View::stop_jobs`].
    #[inline]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context)))]
    async fn handle_download_dictionary(
        &mut self,
        lang: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let Some(service) = self.dict_service.clone() else {
            tracing::warn!(
                lang,
                "No MonolingualDictionaryService available to download dictionary"
            );
            self.update_rows_list(rq, context).await;
            return true;
        };

        let entry = match (service.get_entry_for_lang(lang)).await {
            Ok(Some(e)) => e,
            Ok(None) => {
                tracing::warn!(lang, "No metadata entry found for language; cannot install");
                self.update_rows_list(rq, context).await;
                return true;
            }
            Err(e) => {
                tracing::warn!(lang, error = %e, "Failed to look up dictionary entry");
                self.update_rows_list(rq, context).await;
                return true;
            }
        };

        if !service.try_begin_install(lang) {
            self.update_rows_list(rq, context).await;
            return true;
        }

        self.update_rows_list(rq, context).await;

        let lang_owned = lang.to_string();
        let hub2 = hub.clone();
        let parent_span = tracing::Span::current();
        let wifi_session = context.wifi_session.clone();

        let download_id = ViewId::MessageNotif(ID_FEEDER.next());
        hub.send(
            (Event::Notification(NotificationEvent::ShowPinned(
                download_id,
                fl!("notification-downloading-dictionary", lang = lang),
            )))
            .into(),
        )
        .ok();

        if let Some(job) = &self.dictionary_download_job {
            job.cancel();
        }

        let download_cancel = cadmus_http::CancelFlag::new();
        let span = tracing::info_span!(parent: &parent_span, "dictionary_install_async");
        self.dictionary_download_job = Some(crate::runtime::Job::with_token(
            download_cancel.cancellation_token(),
            move |cancel| {
                async move {
            if cancel.is_cancelled() {
                service.finish_install(&lang_owned);
                hub2.send((Event::Close(download_id)).into()).ok();
                return;
            }
            let _wifi = match wifi_session.acquire("dictionary-download").await {
                Ok(lease) => lease,
                Err(e) => {
                    tracing::error!(error = %e, "Failed to acquire WiFi lease for dictionary download");
                    service.finish_install(&lang_owned);
                    hub2.send((Event::Close(download_id)).into()).ok();
                    hub2.send(
                        (crate::view::Event::DictionaryInstallComplete {
                            lang: lang_owned,
                            result: Err(e.to_string()),
                        })
                        .into(),
                    )
                    .ok();
                    return;
                }
            };

            let result = service
                .install_reserved_dictionary(
                    &lang_owned,
                    &entry,
                    false,
                    &mut |downloaded, total| {
                        use humanize_bytes::humanize_bytes_decimal;
                        let downloaded_str = humanize_bytes_decimal!(downloaded).to_string();
                        let total_str = humanize_bytes_decimal!(total).to_string();
                        let percent = (downloaded as f64 / total as f64 * 100.0) as u8;
                        hub2.send(
                            (Event::Notification(NotificationEvent::UpdateProgress(
                                download_id,
                                percent,
                            )))
                            .into(),
                        )
                        .ok();
                        hub2.send(
                            (Event::Notification(NotificationEvent::UpdateText(
                                download_id,
                                fl!(
                                    "notification-downloading-dictionary-progress",
                                    lang = lang_owned.as_str(),
                                    downloaded = downloaded_str.as_str(),
                                    total = total_str.as_str()
                                ),
                            )))
                            .into(),
                        )
                        .ok();
                    },
                    Some(&download_cancel),
                )
                .await
                .map_err(|e| e.to_string());

            hub2.send((Event::Close(download_id)).into()).ok();
            hub2.send(
                (crate::view::Event::DictionaryInstallComplete {
                    lang: lang_owned,
                    result,
                })
                .into(),
            )
            .ok();
            }
            .instrument(span)
            },
        ));

        true
    }

    /// Opens a modal confirmation dialog before starting a dictionary download.
    #[inline]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context)))]
    async fn handle_dictionary_download_request(
        &mut self,
        lang: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if !context.online && !context.settings.wifi.allows_on_demand() {
            hub.send(
                (Event::Notification(NotificationEvent::Show(fl!("notification-not-online"))))
                    .into(),
            )
            .ok();

            return true;
        }

        self.remove_dictionary_download_confirm(rq);

        let entry = match self.dict_service.as_ref() {
            Some(service) => service.get_entry_for_lang(lang).await.unwrap_or(None),
            None => None,
        };
        let label = dictionary_label(lang, entry.as_ref());

        let dialog = Dialog::builder(
            ViewId::DictionaryDownloadConfirm,
            fl!("settings-dictionaries-confirm-download", lang = label),
        )
        .add_button(
            &fl!("settings-dictionaries-confirm-download-cancel"),
            Event::Close(ViewId::DictionaryDownloadConfirm),
        )
        .add_button(
            &fl!("settings-dictionaries-confirm-download-confirm"),
            Event::Select(EntryId::DownloadDictionary(lang.to_string())),
        )
        .build(context);

        rq.add(RenderData::new(
            dialog.id(),
            *dialog.rect(),
            UpdateMode::Gui,
        ));
        self.children.push(Box::new(dialog));
        true
    }

    /// Removes any active dictionary download confirmation dialog.
    #[inline]
    fn remove_dictionary_download_confirm(&mut self, rq: &mut RenderQueue) {
        if let Some(index) = locate_by_id(self, ViewId::DictionaryDownloadConfirm) {
            let dialog_rect = *self.children[index].rect();
            self.children.remove(index);
            rq.add(RenderData::expose(dialog_rect, UpdateMode::Gui));
        }
    }

    /// Removes the active force-import confirmation dialog, if present.
    #[inline]
    fn remove_force_import_confirm(&mut self, rq: &mut RenderQueue) {
        if let Some(index) = locate_by_id(self, ViewId::ForceImportConfirm) {
            let dialog_rect = *self.children[index].rect();
            self.children.remove(index);
            rq.add(RenderData::expose(dialog_rect, UpdateMode::Gui));
        }
    }

    /// Shows the force-import confirmation dialog.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, rq, context)))]
    fn handle_force_import_request(
        &mut self,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        self.remove_force_import_confirm(rq);

        let dialog = Dialog::builder(
            ViewId::ForceImportConfirm,
            fl!("settings-import-force-full-import-confirm"),
        )
        .add_button(
            &fl!("settings-import-force-full-import-cancel"),
            Event::Close(ViewId::ForceImportConfirm),
        )
        .add_button(
            &fl!("settings-import-force-full-import-confirm-button"),
            Event::ImportLibrary {
                library_index: None,
                force: true,
            },
        )
        .build(context);

        rq.add(RenderData::new(
            dialog.id(),
            *dialog.rect(),
            UpdateMode::Gui,
        ));
        self.children.push(Box::new(dialog));
        true
    }

    /// Starts a confirmed dictionary download and closes the confirmation dialog.
    #[inline]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context)))]
    async fn handle_confirm_dictionary_download(
        &mut self,
        lang: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        self.remove_dictionary_download_confirm(rq);

        if !context.online && !context.settings.wifi.allows_on_demand() {
            hub.send(
                (Event::Notification(NotificationEvent::Show(fl!("notification-not-online"))))
                    .into(),
            )
            .ok();

            return true;
        }

        self.handle_download_dictionary(lang, hub, rq, context)
            .await
    }

    /// Removes the installed dictionary for `lang`, then rebuilds the rows.
    ///
    /// Dest, staging, replaced, and the registry row are owned by
    /// [`MonolingualDictionaryService::remove_installed`]. Any open
    /// `SettingsValueMenu` is closed before rebuilding.
    #[inline]
    async fn handle_delete_dictionary(
        &mut self,
        lang: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if let Some(service) = &self.dict_service {
            (service.remove_installed(lang)).await;
        } else {
            tracing::warn!(
                lang,
                "No MonolingualDictionaryService available to delete dictionary"
            );
        }

        if let Some(menu_index) = locate_by_id(self, ViewId::SettingsValueMenu) {
            self.children.remove(menu_index);
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        }

        self.current_page = 0;
        self.update_rows_list(rq, context).await;
        hub.send((Event::ReindexDictionaries).into()).ok();
        true
    }

    #[inline]
    fn handle_close_view_event(
        &mut self,
        view_id: &ViewId,
        hub: &Hub,
        rq: &mut RenderQueue,
    ) -> bool {
        match view_id {
            ViewId::AutoSuspendInput
            | ViewId::AutosleepGraceInput
            | ViewId::AutoPowerOffInput
            | ViewId::WifiIdleTimeoutInput
            | ViewId::SettingsRetentionInput
            | ViewId::DbBackupRetentionInput
            | ViewId::SettingsValueMenu
            | ViewId::LibraryEditor
            | ViewId::DictionaryDownloadConfirm
            | ViewId::ForceImportConfirm
            | ViewId::AutoFrontlightBrightnessInput
            | ViewId::AutoFrontlightManualCoordinatesInput
            | ViewId::RefreshRateByKindEditor
            | ViewId::NtpServerInput => {
                if let Some(index) = locate_by_id(self, *view_id) {
                    let input_rect = *self.children[index].rect();
                    self.children.remove(index);
                    rq.add(RenderData::expose(input_rect, UpdateMode::Gui));
                }
                hub.send((Event::Focus(None)).into()).ok();
                true
            }
            #[cfg(feature = "tracing")]
            ViewId::OtlpEndpointInput => {
                if let Some(index) = locate_by_id(self, *view_id) {
                    let input_rect = *self.children[index].rect();
                    self.children.remove(index);
                    rq.add(RenderData::expose(input_rect, UpdateMode::Gui));
                }
                hub.send((Event::Focus(None)).into()).ok();
                true
            }
            #[cfg(feature = "profiling")]
            ViewId::PyroscopeEndpointInput => {
                if let Some(index) = locate_by_id(self, *view_id) {
                    let input_rect = *self.children[index].rect();
                    self.children.remove(index);
                    rq.add(RenderData::expose(input_rect, UpdateMode::Gui));
                }
                hub.send((Event::Focus(None)).into()).ok();
                true
            }
            _ => false,
        }
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for CategoryEditor {}

#[async_trait::async_trait(?Send)]
impl View for CategoryEditor {
    fn stop_jobs(&self) {
        if let Some(job) = &self.dictionary_download_job {
            job.cancel();
        }
    }

    fn take_background_jobs(&mut self, jobs: &mut Vec<crate::runtime::Job>) {
        if let Some(job) = self.dictionary_download_job.take() {
            jobs.push(job);
        }
    }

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
        match evt {
            Event::Focus(view_id) => self.handle_focus_event(view_id, hub, rq, context),
            Event::SubMenu(rect, entries) => self.handle_submenu_event(rect, entries, rq, context),
            Event::Select(EntryId::DeleteLibrary(index)) => {
                self.handle_delete_library(*index, rq, context).await
            }
            Event::Select(EntryId::RequestForceImport) => {
                self.handle_force_import_request(rq, context)
            }
            Event::ImportLibrary { force: true, .. } => {
                self.remove_force_import_confirm(rq);
                false
            }
            Event::Select(EntryId::RequestDictionaryDownload(lang)) => {
                self.handle_dictionary_download_request(lang, hub, rq, context)
                    .await
            }
            Event::Select(EntryId::DownloadDictionary(lang)) => {
                self.handle_confirm_dictionary_download(lang, hub, rq, context)
                    .await
            }
            Event::Select(EntryId::DeleteDictionary(lang)) => {
                self.handle_delete_dictionary(lang, hub, rq, context).await
            }
            Event::AddLibrary => self.handle_add_library_event(hub, rq, context),
            Event::EditLibrary(index) => self.handle_edit_library_event(*index, hub, rq, context),
            Event::OpenRefreshRateEditor => {
                self.handle_open_refresh_rate_editor_event(hub, rq, context)
            }
            Event::UpdateLibrary(index, original, library) => {
                self.handle_update_library_event(*index, original.as_deref(), library, rq, context)
                    .await
            }
            Event::Settings(SettingsEvent::LibrariesChanged) => {
                if self.category == Category::Libraries {
                    self.libraries_changed(rq, context).await;
                    true
                } else {
                    false
                }
            }
            Event::Settings(SettingsEvent::RefreshRatesChanged) => {
                if self.category == Category::Reader {
                    self.refresh_rates_changed(rq, context);
                    true
                } else {
                    false
                }
            }
            Event::OpenNamedInput {
                view_id,
                label,
                max_chars,
                initial_text,
            } => self.handle_open_named_input(
                *view_id,
                label.clone(),
                *max_chars,
                initial_text.clone(),
                hub,
                rq,
                context,
            ),
            Event::Close(view_id) => self.handle_close_view_event(view_id, hub, rq),
            Event::DictionaryInstallComplete { lang, result } => {
                match result {
                    Ok(()) => {
                        tracing::info!(lang, "Dictionary installed");

                        self.current_page = 0;
                        self.update_rows_list(rq, context).await;
                        hub.send((Event::ReindexDictionaries).into()).ok();

                        hub.send(
                            (Event::Notification(NotificationEvent::Show(fl!(
                                "notification-downloading-dictionary-completed",
                                lang = lang
                            ))))
                            .into(),
                        )
                        .ok();
                    }
                    Err(e) => {
                        tracing::warn!(lang, error = %e, "Failed to install dictionary");

                        self.current_page = 0;
                        self.update_rows_list(rq, context).await;

                        hub.send(
                            (Event::Notification(NotificationEvent::Show(fl!(
                                "notification-dictionary-install-failed",
                                lang = lang
                            ))))
                            .into(),
                        )
                        .ok();
                    }
                }

                true
            }
            Event::Page(dir) => {
                let new_page = match dir {
                    CycleDir::Previous => self.current_page.saturating_sub(1),
                    CycleDir::Next => {
                        (self.current_page + 1).min(self.pages_count.saturating_sub(1))
                    }
                };
                if new_page != self.current_page {
                    self.current_page = new_page;
                    self.update_rows_list(rq, context).await;
                }
                true
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _context), fields(rect = ?_rect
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

    fn is_background(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::crypto;
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use crate::settings::Settings;
    use std::collections::VecDeque;

    fn create_test_settings_with_libraries(count: usize) -> Settings {
        let mut settings = Settings::default();
        settings.libraries.clear();
        for i in 0..count {
            settings.libraries.push(LibrarySettings {
                name: format!("Library {}", i),
                path: PathBuf::from(format!("/mnt/onboard/lib{}", i)),
                ..Default::default()
            });
        }
        settings
    }

    async fn create_test_category_editor_with_context(context: &mut AppContext) -> CategoryEditor {
        let rect = rect![0, 0, 600, 800];
        let mut rq = RenderQueue::new();

        CategoryEditor::new(rect, Category::Libraries, &mut rq, context).await
    }

    async fn serve_dictionary_catalogue() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        const CATALOGUE: &str = r#"{"en":{"en":{"formats":"df,dic,dictorg,kobo,mobi,stardict","updated":"2026-04-01","words":1381375,"name":"English","name-loc":"English"}}}"#;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let Ok(read) = stream.read(&mut buf).await else {
                    continue;
                };
                let response = if buf[..read].starts_with(b"HEAD ") {
                    "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{CATALOGUE}",
                        CATALOGUE.len()
                    )
                };
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });

        format!("http://127.0.0.1:{port}")
    }

    async fn create_test_dictionary_category_editor(context: &mut AppContext) -> CategoryEditor {
        crypto::init_crypto_provider();
        let rect = rect![0, 0, 600, 800];
        let mut rq = RenderQueue::new();
        let base_url = serve_dictionary_catalogue().await;
        let service = MonolingualDictionaryService::with_base_url(
            &context.database,
            context.device.data_path(DICTIONARIES_DIRNAME).as_path(),
            base_url,
        )
        .expect("failed to create dictionary service");

        CategoryEditor::with_dict_service(
            rect,
            Category::Dictionaries,
            Some(service),
            &mut rq,
            context,
        )
        .await
    }

    async fn create_test_import_category_editor(context: &mut AppContext) -> CategoryEditor {
        let rect = rect![0, 0, 600, 800];
        let mut rq = RenderQueue::new();

        CategoryEditor::new(rect, Category::Import, &mut rq, context).await
    }

    async fn create_test_general_category_editor(context: &mut AppContext) -> CategoryEditor {
        let rect = rect![0, 0, 600, 800];
        let mut rq = RenderQueue::new();

        CategoryEditor::new(rect, Category::General, &mut rq, context).await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_add_library_event() {
        let mut context = create_test_context().await;
        context.settings = Settings::default();
        context.settings.libraries.clear();
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert_eq!(context.settings.libraries.len(), 0);
        let initial_children_count = editor.children.len();

        let handled = editor
            .handle_event(&Event::AddLibrary, &hub, &mut bus, &mut rq, &mut context)
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 0);

        assert_eq!(
            editor.children.len(),
            initial_children_count + 1,
            "Expected +1: one library editor"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_add_library_preserves_structural_children() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(2);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert_eq!(context.settings.libraries.len(), 2);
        let initial_children_count = editor.children.len();

        let handled = editor
            .handle_event(&Event::AddLibrary, &hub, &mut bus, &mut rq, &mut context)
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 2);

        assert_eq!(
            editor.children.len(),
            initial_children_count + 1,
            "Expected children count to increase by 1: one library editor"
        );

        assert_eq!(
            editor.keyboard_index,
            editor.children.len() - 2,
            "keyboard_index should point to the keyboard, two positions before the end after the new library editor"
        );

        assert!(
            editor.keyboard_index < editor.children.len(),
            "keyboard_index out of bounds - structural children were likely removed incorrectly"
        );

        let keyboard_still_exists = editor
            .children
            .iter()
            .any(|child| child.downcast_ref::<ToggleableKeyboard>().is_some());

        assert!(
            keyboard_still_exists,
            "ToggleableKeyboard view should still exist in children after adding library"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_delete_library_event() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(2);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert_eq!(context.settings.libraries.len(), 2);
        assert_eq!(context.settings.libraries[0].name, "Library 0");
        assert_eq!(context.settings.libraries[1].name, "Library 1");

        let row_y = editor.content_rect.min.y + (editor.row_height / 2);
        let point = Point::new(editor.content_rect.min.x + 10, row_y);

        editor
            .handle_event(
                &Event::Gesture(GestureEvent::HoldFingerShort(point, 0)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        rq = RenderQueue::new();

        let handled = editor
            .handle_event(
                &Event::Select(EntryId::DeleteLibrary(0)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 1);
        assert_eq!(context.settings.libraries[0].name, "Library 1");

        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_update_library_event() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(1);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert_eq!(context.settings.libraries.len(), 1);
        assert_eq!(context.settings.libraries[0].name, "Library 0");

        let updated_library = LibrarySettings {
            name: "Updated Library".to_string(),
            path: PathBuf::from("/mnt/onboard/updated"),
            ..Default::default()
        };

        let handled = editor
            .handle_event(
                &Event::UpdateLibrary(
                    0,
                    Some(Box::new(context.settings.libraries[0].clone())),
                    Box::new(updated_library.clone()),
                ),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 1);
        assert_eq!(context.settings.libraries[0].name, "Updated Library");
        assert_eq!(
            context.settings.libraries[0].path,
            PathBuf::from("/mnt/onboard/updated")
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_update_library_event_drops_update_for_a_changed_library() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(1);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let opened_for = context.settings.libraries[0].clone();
        context.settings.libraries[0].name = "Renamed elsewhere".to_string();

        let edited = LibrarySettings {
            name: "Edited".to_string(),
            path: PathBuf::from("/mnt/onboard/edited"),
            ..Default::default()
        };

        let handled = editor
            .handle_event(
                &Event::UpdateLibrary(0, Some(Box::new(opened_for)), Box::new(edited)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 1);
        assert_eq!(context.settings.libraries[0].name, "Renamed elsewhere");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_update_library_event_appends_a_new_library() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(1);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let added = LibrarySettings {
            name: "Added".to_string(),
            path: PathBuf::from("/mnt/onboard/added"),
            ..Default::default()
        };

        let handled = editor
            .handle_event(
                &Event::UpdateLibrary(1, None, Box::new(added)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert_eq!(context.settings.libraries.len(), 2);
        assert_eq!(context.settings.libraries[1].name, "Added");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_edit_library_event() {
        let mut context = create_test_context().await;
        context.settings = create_test_settings_with_libraries(1);
        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let initial_children_count = editor.children.len();

        let handled = editor
            .handle_event(
                &Event::EditLibrary(0),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert_eq!(editor.children.len(), initial_children_count + 1);
        assert!(!rq.is_empty());
    }

    async fn create_test_intermissions_category_editor(context: &mut AppContext) -> CategoryEditor {
        let rect = rect![0, 0, 600, 800];
        let mut rq = RenderQueue::new();

        CategoryEditor::new(rect, Category::Intermissions, &mut rq, context).await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_set_intermission_logo() {
        use crate::settings::{IntermKind, IntermissionDisplay};

        let mut context = create_test_context().await;
        let mut editor = create_test_intermissions_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let handled = crate::view::handle_event(
            &mut editor,
            &Event::Select(EntryId::SetIntermission(
                IntermKind::Suspend,
                IntermissionDisplay::Logo,
            )),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(handled);
        assert!(matches!(
            context.settings.intermissions[IntermKind::Suspend],
            IntermissionDisplay::Logo
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_set_intermission_cover() {
        use crate::settings::{IntermKind, IntermissionDisplay};

        let mut context = create_test_context().await;
        let mut editor = create_test_intermissions_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let handled = crate::view::handle_event(
            &mut editor,
            &Event::Select(EntryId::SetIntermission(
                IntermKind::PowerOff,
                IntermissionDisplay::Cover,
            )),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(handled);
        assert!(matches!(
            context.settings.intermissions[IntermKind::PowerOff],
            IntermissionDisplay::Cover
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_set_intermission_blank_inverted() {
        use crate::settings::{IntermKind, IntermissionDisplay};

        let mut context = create_test_context().await;
        let mut editor = create_test_intermissions_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let handled = crate::view::handle_event(
            &mut editor,
            &Event::Select(EntryId::SetIntermission(
                IntermKind::Share,
                IntermissionDisplay::BlankInverted,
            )),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(handled);
        assert!(matches!(
            context.settings.intermissions[IntermKind::Share],
            IntermissionDisplay::BlankInverted
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_pagination_children_structure() {
        let mut context = create_test_context().await;
        context.settings = Settings::default();
        context.settings.libraries.clear();
        let editor = create_test_category_editor_with_context(&mut context).await;

        let keyboard_still_exists = editor
            .children
            .iter()
            .any(|child| child.downcast_ref::<ToggleableKeyboard>().is_some());
        assert!(
            keyboard_still_exists,
            "ToggleableKeyboard must always be present"
        );
        assert_eq!(
            editor.keyboard_index,
            editor.children.len() - 1,
            "keyboard_index must point to the last child"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_page_navigation_event() {
        let mut context = create_test_context().await;
        context.settings = Settings::default();
        context.settings.libraries.clear();
        for i in 0..50 {
            context.settings.libraries.push(LibrarySettings {
                name: format!("Library {}", i),
                path: PathBuf::from(format!("/mnt/onboard/lib{}", i)),
                ..Default::default()
            });
        }

        let mut editor = create_test_category_editor_with_context(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert_eq!(editor.current_page, 0);
        assert!(
            editor.pages_count > 1,
            "Should have multiple pages with 50 libraries"
        );

        let handled = editor
            .handle_event(
                &Event::Page(CycleDir::Next),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
        assert!(handled);
        assert_eq!(editor.current_page, 1);

        let handled = editor
            .handle_event(
                &Event::Page(CycleDir::Previous),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
        assert!(handled);
        assert_eq!(editor.current_page, 0);

        let handled = editor
            .handle_event(
                &Event::Page(CycleDir::Previous),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
        assert!(handled);
        assert_eq!(editor.current_page, 0, "Should not go below page 0");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_download_dictionary_opens_confirmation_dialog() {
        let mut context = create_test_context().await;
        context.online = true;
        let mut editor = create_test_dictionary_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let initial_children_count = editor.children.len();

        let handled = editor
            .handle_event(
                &Event::Select(EntryId::RequestDictionaryDownload("xy".to_string())),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled, "Download event should be handled");
        assert_eq!(editor.children.len(), initial_children_count + 1);
        assert!(
            locate_by_id(&editor, ViewId::DictionaryDownloadConfirm).is_some(),
            "Dictionary download confirmation dialog should be present"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_redownload_dictionary_opens_confirmation_dialog() {
        let mut context = create_test_context().await;
        context.online = true;
        let mut editor = create_test_dictionary_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let handled = editor
            .handle_event(
                &Event::Select(EntryId::RequestDictionaryDownload("xy".to_string())),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled, "Re-download event should be handled");
        assert!(
            locate_by_id(&editor, ViewId::DictionaryDownloadConfirm).is_some(),
            "Dictionary download confirmation dialog should be present"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_close_dictionary_download_confirmation_removes_dialog() {
        let mut context = create_test_context().await;
        context.online = true;
        let mut editor = create_test_dictionary_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        editor
            .handle_event(
                &Event::Select(EntryId::RequestDictionaryDownload("xy".to_string())),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        let handled = editor
            .handle_event(
                &Event::Close(ViewId::DictionaryDownloadConfirm),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled, "Close event should be handled");
        assert!(
            locate_by_id(&editor, ViewId::DictionaryDownloadConfirm).is_none(),
            "Dictionary download confirmation dialog should be removed"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_download_dictionary_invalid_language_rebuilds_rows() {
        let mut context = create_test_context().await;
        context.online = true;
        let mut editor = create_test_dictionary_category_editor(&mut context).await;

        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq2 = RenderQueue::new();

        let initial_rows_count = editor
            .separator_index
            .saturating_sub(editor.first_row_index);
        assert_eq!(
            initial_rows_count, 1,
            "Editor should list the catalogue served by the loopback mock"
        );

        editor
            .handle_event(
                &Event::Select(EntryId::RequestDictionaryDownload("xy".to_string())),
                &hub,
                &mut bus,
                &mut rq2,
                &mut context,
            )
            .await;

        let handled = editor
            .handle_event(
                &Event::Select(EntryId::DownloadDictionary("xy".to_string())),
                &hub,
                &mut bus,
                &mut rq2,
                &mut context,
            )
            .await;

        assert!(handled, "Download event should be handled");
        assert!(
            locate_by_id(&editor, ViewId::DictionaryDownloadConfirm).is_none(),
            "Dictionary download confirmation dialog should be removed"
        );

        let rows_count_after = editor
            .separator_index
            .saturating_sub(editor.first_row_index);

        assert_eq!(
            initial_rows_count, rows_count_after,
            "Row count unchanged after download attempt (early return triggers rebuild)"
        );
        assert!(
            !rq2.is_empty(),
            "RenderQueue should have render requests from update_rows_list()"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_force_import_opens_confirmation_dialog() {
        let mut context = create_test_context().await;
        let mut editor = create_test_import_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        assert!(
            locate_by_id(&editor, ViewId::ForceImportConfirm).is_none(),
            "Force import confirmation dialog should not be present initially"
        );

        let handled = editor
            .handle_event(
                &Event::Select(EntryId::RequestForceImport),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled, "RequestForceImport event should be handled");
        assert!(
            locate_by_id(&editor, ViewId::ForceImportConfirm).is_some(),
            "Force import confirmation dialog should be present"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_close_force_import_confirmation_removes_dialog() {
        let mut context = create_test_context().await;
        let mut editor = create_test_import_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        editor
            .handle_event(
                &Event::Select(EntryId::RequestForceImport),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        let handled = editor
            .handle_event(
                &Event::Close(ViewId::ForceImportConfirm),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled, "Close event should be handled");
        assert!(
            locate_by_id(&editor, ViewId::ForceImportConfirm).is_none(),
            "Force import confirmation dialog should be removed"
        );
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_close_general_named_inputs_removes_overlay_and_clears_focus() {
        let mut context = create_test_context().await;
        let mut editor = create_test_general_category_editor(&mut context).await;

        for view_id in [
            ViewId::AutoFrontlightBrightnessInput,
            ViewId::AutoFrontlightManualCoordinatesInput,
            ViewId::WifiIdleTimeoutInput,
        ] {
            let (hub, mut receiver) = crate::view::hub_channel();
            let mut bus = VecDeque::new();
            let mut rq = RenderQueue::new();

            let handled = editor
                .handle_event(
                    &Event::OpenNamedInput {
                        view_id,
                        label: "Test".to_string(),
                        max_chars: 16,
                        initial_text: "1".to_string(),
                    },
                    &hub,
                    &mut bus,
                    &mut rq,
                    &mut context,
                )
                .await;

            assert!(handled, "OpenNamedInput event should be handled");
            assert!(locate_by_id(&editor, view_id).is_some());

            let focus_event = receiver.recv().await.unwrap();
            assert!(matches!(focus_event.event, Event::Focus(Some(id)) if id == view_id));
            editor.focus = Some(view_id);

            let handled = editor
                .handle_event(
                    &Event::Close(view_id),
                    &hub,
                    &mut bus,
                    &mut rq,
                    &mut context,
                )
                .await;

            assert!(handled, "Close event should be handled");
            assert!(locate_by_id(&editor, view_id).is_none());

            let focus_event = receiver.recv().await.unwrap();
            assert!(matches!(focus_event.event, Event::Focus(None)));
            editor
                .handle_event(&focus_event.event, &hub, &mut bus, &mut rq, &mut context)
                .await;
            assert_eq!(editor.focus, None);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_import_library_force_true_closes_confirmation_dialog() {
        let mut context = create_test_context().await;
        let mut editor = create_test_import_category_editor(&mut context).await;
        let (hub, _receiver) = crate::view::hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        editor
            .handle_event(
                &Event::Select(EntryId::RequestForceImport),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(
            locate_by_id(&editor, ViewId::ForceImportConfirm).is_some(),
            "Force import confirmation dialog should be open"
        );

        editor
            .handle_event(
                &Event::ImportLibrary {
                    library_index: None,
                    force: true,
                },
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(
            locate_by_id(&editor, ViewId::ForceImportConfirm).is_none(),
            "Force import confirmation dialog should be removed after force import"
        );
    }
}
