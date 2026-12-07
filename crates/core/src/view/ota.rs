#[expect(deprecated)]
use super::button::Button;
use super::device_auth::DeviceAuthView;
use super::dialog::Dialog;
use super::input_field::InputField;
use super::label::Label;
use super::notification::Notification;
use super::progress_bar::ProgressBar;
use super::toggleable_keyboard::ToggleableKeyboard;
use super::{
    Align, Bus, EntryId, Event, Hub, ID_FEEDER, Id, NotificationEvent, RenderData, RenderQueue,
    UpdateMode, View, ViewId,
};
use crate::color::WHITE;
use crate::device::inhibitor::{Inhibitor, InhibitorError, Kind};
use crate::device::wifi::WifiSession;
use crate::device::{AppContext, ExitStatus};
use crate::device::{DeviceIdentity as _, DevicePaths as _};
use crate::fl;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::geom::Rectangle;
use crate::gesture::GestureEvent;
use crate::github::GithubClient;
use crate::github::device_flow;
use crate::github::token_store::TokenStore;
use crate::ota::{
    DeployOutcome, DownloadedArtifact, OtaClient, OtaError, OtaProgress, clean_bundled_files,
    cleanup_ota_cancel,
};
use crate::unit::scale_by_dpi;
use crate::version::VersionComparison;
use crate::view::BIG_BAR_HEIGHT;
use crate::view::filler::Filler;
use crate::view::github::{GithubEvent, StableReleaseCheckOutcome};
use cadmus_http::{CancelFlag, CancelFunc};
use secrecy::SecretString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{Instrument, error, info};

#[derive(Debug, Copy, Clone, Hash, Eq, PartialEq)]
pub enum OtaViewId {
    Main,
    SourceSelection,
    PrInput,
    DeviceAuth,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum OtaEntryId {
    DefaultBranch,
    StableRelease,
}

/// Attempts to show the OTA update view with validation checks.
///
/// This function validates prerequisites before showing the OTA view:
/// - Checks if WiFi is enabled
///
/// If validation fails, a notification is added to the view hierarchy instead.
///
/// # Arguments
///
/// * `view` - The parent view to add either OTA view or notification to
/// * `hub` - Event hub for sending events
/// * `rq` - Render queue for UI updates
/// * `context` - Application context containing settings and WiFi state
///
/// # Returns
///
/// `true` if the OTA view was successfully shown, `false` if validation failed
/// and a notification was shown instead.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip_all, ret(level=tracing::Level::TRACE),
        ret(level = tracing::Level::TRACE)
    )
)]
pub async fn show_ota_view(
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
) -> bool {
    #[cfg(feature = "tracing")]
    tracing::trace!("showing ota view");

    if !ensure_ota_online(view, hub, rq, context) {
        return false;
    }

    let ota_view = OtaView::new(context).await;
    view.children_mut()
        .push(Box::new(ota_view) as Box<dyn View>);
    true
}

/// Attempts to show the OTA update view already downloading an exact target.
///
/// The target was confirmed on another screen, so this skips the source
/// dialog, the Pull request number screen and the Stable release version
/// check. The network validation and notification match [`show_ota_view`].
///
/// Returns `true` if the OTA view was shown, `false` if validation failed and
/// a notification was shown instead.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip_all, ret(level=tracing::Level::TRACE),
        ret(level = tracing::Level::TRACE)
    )
)]
pub async fn show_ota_view_for(
    target: OtaDownloadKind,
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
) -> bool {
    #[cfg(feature = "tracing")]
    tracing::trace!("showing ota view for exact target");

    if !ensure_ota_online(view, hub, rq, context) {
        return false;
    }

    let mut ota_view = OtaView::new(context).await;
    ota_view.start_target_download(target, hub, rq, context);
    view.children_mut()
        .push(Box::new(ota_view) as Box<dyn View>);
    true
}

fn ensure_ota_online(
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
) -> bool {
    if !context.online && !context.settings.wifi.allows_on_demand() {
        let notif = Notification::new(
            None,
            fl!("notification-not-online"),
            false,
            hub,
            rq,
            context,
        );
        view.children_mut().push(Box::new(notif) as Box<dyn View>);
        return false;
    }
    true
}

/// Which download to resume after device flow authentication completes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingDownload {
    PrInputPending,
    StableReleaseCheck,
    Download(OtaDownloadKind),
}

/// One OTA download target: a menu choice or an exact confirmed Build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtaDownloadKind {
    /// GitHub Actions artifact from a pull request build.
    Pr(u32),
    /// Latest artifact from the repository default branch.
    DefaultBranch,
    /// Stable release with a known tag.
    StableRelease { tag: String },
    /// The exact workflow run confirmed for a pull request.
    PullRequestBuild {
        number: u32,
        run_id: u64,
        head_sha: String,
    },
    /// The exact workflow run confirmed for the default branch.
    MainBranchBuild { run_id: u64, head_sha: String },
}

impl OtaDownloadKind {
    fn progress_label(&self, percent: u8) -> String {
        match self {
            Self::Pr(pr_number)
            | Self::PullRequestBuild {
                number: pr_number, ..
            } => fl!(
                "ota-downloading-pr",
                pr_number = pr_number,
                percent = percent
            ),
            Self::DefaultBranch | Self::MainBranchBuild { .. } => {
                fl!("ota-downloading-default-branch", percent = percent)
            }
            Self::StableRelease { .. } => {
                fl!("ota-downloading-stable-release", percent = percent)
            }
        }
    }

    fn requires_github_token(&self) -> bool {
        !matches!(self, Self::StableRelease { .. })
    }
}

/// UI view for downloading and installing OTA updates from GitHub.
///
/// Manages two screens:
/// 1. Source selection dialog - asks where to download from
///    (Stable Release, Main Branch, or PR Build)
/// 2. PR input screen - prompts for PR number input (only for PR Build)
///
/// Once a download starts, the view transitions to a full-screen progress
/// screen showing a status label, a [`ProgressBar`], and a Cancel button.
/// Downloads run on the runtime via [`run_ota_download`]. On successful
/// deployment the label updates to "Installing and rebooting…" and the app
/// reboots automatically via [`Event::Exit`] with [`ExitStatus::Reboot`].
///
/// When a GitHub token is required but not present, the view pushes a
/// [`DeviceAuthView`] child to guide the user through device flow
/// authentication. Once authorized, the pending download resumes automatically.
///
/// # Security
///
/// The GitHub token is securely stored using `SecretString` to prevent
/// accidental exposure in logs or debug output.
pub struct OtaView {
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    view_id: ViewId,
    auth: device_flow::ResolvedAuth,
    keyboard_index: Option<usize>,
    pending_download: Option<PendingDownload>,
    /// Index into `children` of the status `Label` shown during download.
    status_label_index: Option<usize>,
    /// Index into `children` of the `ProgressBar` shown during download.
    progress_bar_index: Option<usize>,
    /// Index into `children` of the Cancel button shown during download.
    cancel_button_index: Option<usize>,
    cancelled: Arc<CancelFlag>,
    download_in_progress: bool,
    download_committed: bool,
    /// The in-flight download. Dropping the view cancels it, so a download can
    /// never outlive the overlay that reports its progress.
    download_job: Option<crate::runtime::Job>,
    /// The in-flight stable-release version check, owned for the same reason.
    check_job: Option<crate::runtime::Job>,
    /// Target passed to the most recent download job, for view tests.
    #[cfg(test)]
    started_kind: Option<OtaDownloadKind>,
}

impl OtaView {
    /// Creates a new OTA view.
    ///
    /// Attempts to load a previously saved GitHub token from the database. If
    /// none is found the view will prompt for device flow authentication when
    /// a token-gated download is requested.
    ///
    /// Initially displays the source selection dialog asking where to
    /// download updates from.
    ///
    /// # Arguments
    ///
    /// * `context` - Application context containing fonts and device information
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn new(context: &mut AppContext) -> OtaView {
        let id = ID_FEEDER.next();
        let view_id = ViewId::Ota(OtaViewId::Main);
        let (width, height) = context.device.dims();

        let token_store = TokenStore::new(&context.database, &context.encryption);
        let auth = match device_flow::ResolvedAuth::load(&token_store).await {
            Ok(auth) => auth,
            Err(e) => {
                tracing::warn!(error = %e, "Failed to load saved GitHub token");
                device_flow::ResolvedAuth::empty()
            }
        };

        let mut children: Vec<Box<dyn View>> = Vec::new();

        children.push(Box::new(Filler::new(
            rect![0, 0, width as i32, height as i32],
            WHITE,
        )));

        let source_dialog = Self::build_source_selection_dialog(context);
        children.push(Box::new(source_dialog));

        OtaView {
            id,
            rect: rect![0, 0, width as i32, height as i32],
            children,
            view_id,
            auth,
            keyboard_index: None,
            pending_download: None,
            status_label_index: None,
            progress_bar_index: None,
            cancel_button_index: None,
            cancelled: Arc::new(CancelFlag::new()),
            download_in_progress: false,
            download_committed: false,
            download_job: None,
            check_job: None,
            #[cfg(test)]
            started_kind: None,
        }
    }

    /// Builds the source selection dialog.
    #[inline]
    fn build_source_selection_dialog(context: &mut AppContext) -> Dialog {
        let builder = Dialog::builder(
            ViewId::Ota(OtaViewId::Main),
            "Where to check for updates?".to_string(),
        );

        #[cfg(not(feature = "test"))]
        let mut builder = builder;

        #[cfg(not(feature = "test"))]
        {
            builder = builder.add_button(
                "Stable Release",
                Event::Select(EntryId::Ota(OtaEntryId::StableRelease)),
            );
        }

        builder
            .add_button(
                "Main Branch",
                Event::Select(EntryId::Ota(OtaEntryId::DefaultBranch)),
            )
            .add_button("PR Build", Event::Show(ViewId::Ota(OtaViewId::PrInput)))
            .build(context)
    }

    /// Builds the PR input screen with title, input field, and keyboard.
    fn build_pr_input_screen(&mut self, context: &mut AppContext) {
        let dpi = context.device.dpi();
        let (width, height) = context.device.dims();

        self.children.clear();
        self.status_label_index = None;
        self.progress_bar_index = None;
        self.keyboard_index = None;

        self.children.push(Box::new(Filler::new(
            rect![0, 0, width as i32, height as i32],
            WHITE,
        )));

        let font = font_from_style(&mut context.fonts, &NORMAL_STYLE, dpi);
        let x_height = font.x_heights.0 as i32;
        let padding = font.em() as i32;

        let dialog_width = scale_by_dpi(width as f32, dpi) as i32;
        let dialog_height = scale_by_dpi(BIG_BAR_HEIGHT, dpi) as i32;
        let dx = (width as i32 - dialog_width) / 2;
        let dy = (height as i32) / 3 - dialog_height / 2;
        let rect = rect![dx, dy, dx + dialog_width, dy + dialog_height];

        let title_rect = rect![
            rect.min.x + padding,
            rect.min.y + padding,
            rect.max.x - padding,
            rect.min.y + padding + 3 * x_height
        ];
        let title = Label::new(title_rect, fl!("ota-pr-input-title"), Align::Center);
        self.children.push(Box::new(title));

        let input_rect = rect![
            rect.min.x + 2 * padding,
            rect.min.y + padding + 4 * x_height,
            rect.max.x - 2 * padding,
            rect.min.y + padding + 8 * x_height
        ];
        let input = InputField::new(input_rect, ViewId::Ota(OtaViewId::PrInput));
        self.children.push(Box::new(input));

        let screen_rect = rect![0, 0, width as i32, height as i32];
        let keyboard = ToggleableKeyboard::new(screen_rect, true);
        self.children.push(Box::new(keyboard));
        self.keyboard_index = Some(self.children.len() - 1);

        self.rect = rect![0, 0, width as i32, height as i32];
    }

    /// Builds the full-screen progress screen shown during download/deployment.
    ///
    /// Clears all existing children and adds:
    /// 1. A white full-screen [`Filler`] background
    /// 2. A centered [`Label`] with the given status text
    /// 3. A centered [`ProgressBar`] below the label
    /// 4. A Cancel [`Button`] below the progress bar
    ///
    /// The indices of the label, progress bar, and cancel button are stored so
    /// they can be updated incrementally as progress events arrive.
    #[expect(deprecated)]
    fn build_progress_screen(&mut self, status: &str, context: &mut AppContext) {
        let dpi = context.device.dpi();
        let (width, height) = context.device.dims();

        self.children.clear();
        self.status_label_index = None;
        self.progress_bar_index = None;
        self.cancel_button_index = None;
        self.keyboard_index = None;
        self.download_committed = false;

        self.children.push(Box::new(Filler::new(
            rect![0, 0, width as i32, height as i32],
            WHITE,
        )));

        let font = font_from_style(&mut context.fonts, &NORMAL_STYLE, dpi);
        let label_height = font.x_heights.0 as i32 * 3;
        let bar_height = scale_by_dpi(40.0, dpi) as i32;
        let bar_width = (width as f32 * 0.6) as i32;
        let center_y = height as i32 / 2;
        let gap = scale_by_dpi(24.0, dpi) as i32;

        let label_rect = rect![
            0,
            center_y - label_height - gap / 2,
            width as i32,
            center_y - gap / 2
        ];
        self.children.push(Box::new(Label::new(
            label_rect,
            status.to_string(),
            Align::Center,
        )));
        self.status_label_index = Some(self.children.len() - 1);

        let bar_x = (width as i32 - bar_width) / 2;
        let bar_rect = rect![
            bar_x,
            center_y + gap / 2,
            bar_x + bar_width,
            center_y + gap / 2 + bar_height
        ];
        self.children.push(Box::new(ProgressBar::new(bar_rect, 0)));
        self.progress_bar_index = Some(self.children.len() - 1);

        let button_width = scale_by_dpi(200.0, dpi) as i32;
        let button_height = scale_by_dpi(40.0, dpi) as i32;
        let button_x = (width as i32 - button_width) / 2;
        let button_y = center_y + gap / 2 + bar_height + gap;
        let cancel_rect = rect![
            button_x,
            button_y,
            button_x + button_width,
            button_y + button_height
        ];
        self.children.push(Box::new(Button::new(
            cancel_rect,
            Event::Close(self.view_id),
            fl!("ota-download-cancel"),
        )));
        self.cancel_button_index = Some(self.children.len() - 1);

        self.rect = rect![0, 0, width as i32, height as i32];
    }

    /// Resets cancel state and marks a new download as in progress.
    fn begin_download(&mut self) {
        self.cancelled = Arc::new(CancelFlag::new());
        self.download_in_progress = true;
        self.download_committed = false;
    }

    /// Signals the background download thread to stop and clean up.
    fn cancel_download(&self) {
        self.cancelled.request_cancel();
    }

    /// Removes the Cancel button after the update is committed to disk.
    fn hide_cancel_button(&mut self, rq: &mut RenderQueue) {
        if let Some(idx) = self.cancel_button_index.take()
            && let Some(child) = self.children.get(idx)
        {
            let button_rect = *child.rect();
            self.children.remove(idx);
            self.shift_child_indices_after_remove(idx);
            rq.add(RenderData::expose(button_rect, UpdateMode::Gui));
        }
    }

    fn shift_child_indices_after_remove(&mut self, removed: usize) {
        for index in [
            &mut self.status_label_index,
            &mut self.progress_bar_index,
            &mut self.cancel_button_index,
        ] {
            if let Some(i) = index
                && *i > removed
            {
                *i -= 1;
            }
        }
    }

    /// Toggles keyboard visibility based on focus state.
    fn toggle_keyboard(
        &mut self,
        visible: bool,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Some(idx) = self.keyboard_index {
            if let Some(keyboard) = self.children.get_mut(idx) {
                if let Some(kb) = keyboard.downcast_mut::<ToggleableKeyboard>() {
                    kb.set_visible(visible, hub, rq, context);
                }
            }
        }
    }

    /// Handles submission of PR number from input field.
    ///
    /// Validates the input, transitions to the progress screen, and initiates
    /// the download. The view stays alive so it can receive progress events and
    /// handle token-invalid errors.
    async fn handle_pr_submission(
        &mut self,
        text: &str,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if let Ok(pr_number) = text.trim().parse::<u32>() {
            let kind = OtaDownloadKind::Pr(pr_number);
            self.pending_download = Some(PendingDownload::Download(kind.clone()));
            self.build_progress_screen(&kind.progress_label(0), context);
            rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
            self.start_artifact_download(kind, hub, context);
        } else {
            hub.send(
                (Event::Notification(NotificationEvent::Show(fl!("ota-invalid-pr-number")))).into(),
            )
            .ok();
        }
    }

    /// Handles tap gesture outside the dialog and keyboard areas.
    ///
    /// Closes the view when user taps outside to dismiss.
    ///
    /// # Arguments
    ///
    /// * `tap_position` - The position where the tap occurred
    /// * `context` - Application context containing keyboard rectangle
    /// * `hub` - Event hub for sending close event
    fn handle_outside_tap(
        &mut self,
        tap_position: crate::geom::Point,
        context: &AppContext,
        hub: &Hub,
        rq: &mut RenderQueue,
    ) {
        if !self.rect.includes(tap_position)
            && !context.kb_rect.includes(tap_position)
            && !context.kb_rect.is_empty()
        {
            if self.download_in_progress && !self.download_committed {
                self.show_canceling(rq);
            } else {
                hub.send((Event::Close(self.view_id)).into()).ok();
            }
        }
    }

    /// Returns the GitHub token used for OTA, including a debug-build
    /// `GH_TOKEN` environment override when present and not suppressed.
    fn effective_github_token(&self) -> Option<SecretString> {
        self.auth.effective()
    }

    /// Restarts the in-flight download with the currently effective token.
    async fn resume_pending_download(&mut self, hub: &Hub, context: &mut AppContext) {
        match self.pending_download.clone() {
            Some(PendingDownload::Download(kind)) => {
                self.start_artifact_download(kind, hub, context);
            }
            Some(PendingDownload::StableReleaseCheck) => {
                self.on_select_stable_release(hub, context).await;
            }
            Some(PendingDownload::PrInputPending) | None => {}
        }
    }

    /// Consumes a **child-bus** close (Cancel button) during an in-flight download.
    ///
    /// The Cancel button pushes [`Event::Close`] onto the view bus. This method
    /// requests cancellation, updates the button to “Canceling…”, and returns
    /// `true` so the event is not forwarded to the hub. The overlay stays up
    /// until the worker finishes cleanup and sends [`Event::Close`] on the hub.
    ///
    /// Hub `Close` is different: the main loop removes the child by id and
    /// never calls this. Worker failure paths (low battery, offline, download
    /// error) use hub `Close`, so the overlay is torn down immediately.
    fn on_close_during_download(&mut self, rq: &mut RenderQueue) -> bool {
        if self.download_in_progress && !self.download_committed {
            self.show_canceling(rq);
            true
        } else {
            false
        }
    }

    #[expect(deprecated)]
    fn show_canceling(&mut self, rq: &mut RenderQueue) {
        self.cancel_download();
        if let Some(idx) = self.cancel_button_index
            && let Some(button) = self.children.get_mut(idx)
            && let Some(button) = button.downcast_mut::<Button>()
        {
            button.set_text(fl!("ota-download-canceling"), rq);
        }
    }

    /// Shows the progress screen and starts downloading one exact target.
    ///
    /// When a token-gated target has no token, this replaces the progress
    /// screen with a [`DeviceAuthView`] and keeps the target pending so
    /// authentication resumes it.
    fn start_target_download(
        &mut self,
        kind: OtaDownloadKind,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.build_progress_screen(&kind.progress_label(0), context);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));

        let pending = PendingDownload::Download(kind.clone());
        if kind.requires_github_token() && !self.require_github_token(pending, hub, rq, context) {
            return;
        }

        self.pending_download = Some(PendingDownload::Download(kind.clone()));
        self.start_artifact_download(kind, hub, context);
    }

    /// Checks that a GitHub token is available.
    ///
    /// Returns `true` if a token is present and the caller may proceed.
    /// If no token is found, pushes a [`DeviceAuthView`] child to guide the
    /// user through device flow authentication and returns `false`.
    fn require_github_token(
        &mut self,
        pending: PendingDownload,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if self.effective_github_token().is_some() {
            return true;
        }

        tracing::info!("No GitHub token found, starting device flow");
        self.pending_download = Some(pending);
        let auth_view = DeviceAuthView::new(hub, context);
        self.children.push(Box::new(auth_view) as Box<dyn View>);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        false
    }

    fn start_artifact_download(
        &mut self,
        kind: OtaDownloadKind,
        hub: &Hub,
        context: &mut AppContext,
    ) {
        let github_token = if kind.requires_github_token() {
            let Some(token) = self.effective_github_token() else {
                tracing::error!(
                    "GitHub token is missing when starting download, this code path should be unreachable due to prior validation"
                );
                return;
            };
            Some(token)
        } else {
            self.effective_github_token()
        };

        #[cfg(test)]
        {
            self.started_kind = Some(kind.clone());
        }

        self.begin_download();
        self.download_job = Some(run_ota_download(OtaDownloadContext {
            kind,
            hub: hub.clone(),
            ota_view_id: self.view_id,
            tmp_dir: context.device.tmp_dir(),
            install_dir: context.device.install_dir(),
            github_token,
            cancelled: Arc::clone(&self.cancelled),
            wifi_session: context.wifi_session.clone(),
            inhibitor: Arc::clone(&context.inhibitor),
        }));
    }
}

/// Parameters for a background OTA download started by [`run_ota_download`].
struct OtaDownloadContext {
    kind: OtaDownloadKind,
    hub: Hub,
    ota_view_id: ViewId,
    tmp_dir: PathBuf,
    install_dir: PathBuf,
    github_token: Option<SecretString>,
    cancelled: Arc<CancelFlag>,
    wifi_session: Arc<WifiSession>,
    inhibitor: Arc<Inhibitor>,
}

/// Deletes partial download and staging files after user cancellation.
///
/// The download job's [`crate::runtime::DropGuard`] closes the overlay.
async fn finish_ota_cancelled(tmp_dir: &Path, deploy_path: &Path) {
    cleanup_ota_cancel(tmp_dir, deploy_path).await;
}

/// Completes a published OTA install, including the committed-but-not-durable
/// case where parent-directory sync failed after rename.
///
/// The space check before the commit credits the files that
/// [`clean_bundled_files`] frees. When that cleanup fails, the credit may not
/// have materialised, so the bundle is checked again against the space that is
/// free now. A bundle that does not fit is withdrawn, because the reboot would
/// otherwise unpack it into a full filesystem.
///
/// Returns whether the reboot should proceed.
async fn finish_successful_deploy(hub: &Hub, install_dir: &Path, outcome: DeployOutcome) -> bool {
    if let DeployOutcome::CommittedNotDurable { path, error } = &outcome {
        tracing::warn!(
            path = ?path,
            error = %error,
            "OTA bundle committed but parent directory was not synced"
        );
    }

    if let Err(e) = clean_bundled_files(install_dir).await {
        tracing::warn!(path = ?install_dir, error = %e, "Failed to clean bundled OTA files");
        if let Err(error) = OtaClient::ensure_committed_bundle_fits(outcome.path()).await {
            withdraw_unfit_bundle(hub, outcome.path(), &error).await;
            return false;
        }
    }
    send_ota_progress(hub, fl!("ota-installing-and-rebooting"), 100, false);
    true
}

/// Deletes a published bundle that cannot be unpacked and tells the user why.
async fn withdraw_unfit_bundle(hub: &Hub, bundle_path: &Path, error: &OtaError) {
    error!(
        path = ?bundle_path,
        error = %error,
        "Published OTA bundle does not fit after a failed cleanup; withdrawing it"
    );
    if let Err(remove_error) = tokio::fs::remove_file(bundle_path).await {
        tracing::warn!(
            path = ?bundle_path,
            error = %remove_error,
            "Failed to withdraw the OTA bundle"
        );
    }
    hub.send(
        (Event::Notification(NotificationEvent::Show(ota_failure_notification(
            error,
            fl!("ota-deployment-failed"),
        ))))
        .into(),
    )
    .ok();
}

fn report_artifact_download_progress(hub: &Hub, kind: &OtaDownloadKind, ota_progress: OtaProgress) {
    match ota_progress {
        OtaProgress::DownloadingArtifact { downloaded, total } => {
            let percent = (downloaded as f32 / total as f32 * 100.0) as u8;
            send_ota_progress(hub, kind.progress_label(percent), percent, true);
        }
        OtaProgress::Decompressing { done, total } => {
            let percent = (done as f32 / total.max(1) as f32 * 100.0).min(100.0) as u8;
            send_ota_progress(
                hub,
                fl!("ota-decompressing", percent = percent),
                percent,
                true,
            );
        }
        _ => {}
    }
}

/// Sends an [`Event::OtaDownloadProgress`] update to the UI thread.
fn send_ota_progress(hub: &Hub, label: String, percent: u8, cancelable: bool) {
    hub.send(
        (Event::OtaDownloadProgress {
            label,
            percent,
            cancelable,
        })
        .into(),
    )
    .ok();
}

/// Runs an OTA download and deployment on the runtime.
///
/// Sends [`Event::OtaDownloadProgress`] during the download and deployment.
/// Progress events set `cancelable: true` until `KoboRoot.tgz` is committed;
/// the UI hides the Cancel button when `cancelable` becomes `false`.
///
/// On success, sends a final progress update ("Installing and rebooting…").
/// The job is owned by the overlay, so it stops when the overlay closes. After
/// the WiFi lease and suspend inhibitor drop, it requests reboot on the hub.
/// The main loop drains the hub after stopping its producers, so a committed
/// install is not abandoned between the request and the exit it triggers.
///
/// On user cancellation, deletes partial download and staging files via
/// [`finish_ota_cancelled`] and closes the view without rebooting. The cancel
/// token is observed while waiting for the WiFi lease, verifying scopes,
/// looking up the artifact, and during the download itself.
///
/// On a 401 or insufficient-scopes response, sends [`Event::Github`] with
/// [`GithubEvent::TokenInvalid`] without closing the view so re-authentication
/// can proceed.
///
/// Acquires a Full `"ota"`
/// [`InhibitorGuard`](crate::device::inhibitor::InhibitorGuard) before the
/// WiFi lease `"ota-download"`, so Auto Suspend and user exits stay blocked
/// while the radio comes up (up to 60s). Both drop before the reboot request
/// (and when the task exits on cancel, failure, re-auth, or panic). Success
/// sends [`Event::ClearDeferredSuspend`] **before** the Full guard drops, then
/// queues reboot so a deferred Auto Suspend does not race the reboot.
///
/// [`crate::runtime::DropGuard`] sends failure [`Event::Close`] events on the
/// hub, so the main loop removes the overlay. A panic sends the same close
/// through [`crate::runtime::UnwindGuard`]. The runtime keeps the process
/// alive, so the overlay would otherwise stay up. That is not the Cancel-button
/// path (see [`OtaView::on_close_during_download`]).
fn run_ota_download(ctx: OtaDownloadContext) -> crate::runtime::Job {
    let OtaDownloadContext {
        kind,
        hub,
        ota_view_id,
        tmp_dir,
        install_dir,
        github_token,
        cancelled,
        wifi_session,
        inhibitor,
    } = ctx;

    let parent_span = tracing::Span::current();
    let span = match &kind {
        OtaDownloadKind::Pr(pr_number) => tracing::info_span!(
            parent: &parent_span,
            "pr_download_async",
            pr_number = *pr_number
        ),
        OtaDownloadKind::DefaultBranch => {
            tracing::info_span!(parent: &parent_span, "default_branch_download_async")
        }
        OtaDownloadKind::StableRelease { tag } => tracing::info_span!(
            parent: &parent_span,
            "stable_release_download_async",
            tag = tag.as_str()
        ),
        OtaDownloadKind::PullRequestBuild {
            number,
            run_id,
            head_sha,
        } => tracing::info_span!(
            parent: &parent_span,
            "pr_build_download_async",
            pr_number = *number,
            run_id = *run_id,
            head_sha = head_sha.as_str()
        ),
        OtaDownloadKind::MainBranchBuild { run_id, head_sha } => tracing::info_span!(
            parent: &parent_span,
            "main_branch_build_download_async",
            run_id = *run_id,
            head_sha = head_sha.as_str()
        ),
    };
    let reboot_hub = hub.clone();
    let job_cancel = cancelled.cancellation_token();
    crate::runtime::Job::with_token(job_cancel, move |job_cancel| async move {
        let mut unwind_guard = crate::runtime::UnwindGuard::arm({
            let hub = hub.clone();
            move || close_ota_view_after_panic(&hub, ota_view_id)
        });
        let committed = async move {
            let hub2 = hub.clone();
            let should_cancel = CancelFunc::from_flag(&cancelled);
            let mut close_on_drop = crate::runtime::DropGuard::arm({
                let hub = hub2.clone();
                move || {
                    hub.send((Event::Close(ota_view_id)).into()).ok();
                }
            });

            let _full_hold = match inhibitor.acquire(Kind::Full, "ota").await {
                Ok(guard) => guard,
                Err(InhibitorError::BatteryTooLow) => {
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(fl!("ota-battery-too-low"))))
                            .into(),
                    )
                    .ok();
                    return false;
                }
                Err(error @ InhibitorError::WakeLockWriteFailed) => {
                    error!(error = %error, "OTA could not acquire kernel wake-lock protection");
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(fl!("ota-download-failed"))))
                            .into(),
                    )
                    .ok();
                    return false;
                }
                Err(InhibitorError::WorkerFailed) => {
                    error!("OTA inhibitor acquisition worker failed");
                    return false;
                }
            };

            let _wifi = match tokio::select! {
                biased;
                _ = job_cancel.cancelled() => return false,
                lease = wifi_session.acquire("ota-download") => lease,
            } {
                Ok(lease) => lease,
                Err(e) => {
                    error!(error = %e, "Failed to acquire WiFi lease for OTA download");
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(fl!(
                            "notification-not-online"
                        ))))
                        .into(),
                    )
                    .ok();
                    return false;
                }
            };

            let github = match GithubClient::new(github_token) {
                Ok(c) => c,
                Err(e) => {
                    error!(error = %e, "Failed to create GitHub client");
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(fl!(
                            "ota-client-build-failed"
                        ))))
                        .into(),
                    )
                    .ok();
                    return false;
                }
            };

            let client = OtaClient::new(github, tmp_dir.clone(), install_dir.clone());
            let deploy_path = client.deploy_path();

            let initial_label = kind.progress_label(0);
            send_ota_progress(&hub2, initial_label, 0, true);

            let progress = |ota_progress| {
                report_artifact_download_progress(&hub2, &kind, ota_progress);
            };
            let download_result = match &kind {
                OtaDownloadKind::Pr(pr_number) => {
                    crate::runtime::race_cancel(
                        &job_cancel,
                        client.download_pr_artifact(*pr_number, progress, Some(cancelled.as_ref())),
                    )
                    .await
                }
                OtaDownloadKind::DefaultBranch => {
                    crate::runtime::race_cancel(
                        &job_cancel,
                        client.download_default_branch_artifact(progress, Some(cancelled.as_ref())),
                    )
                    .await
                }
                OtaDownloadKind::StableRelease { tag } => {
                    crate::runtime::race_cancel(
                        &job_cancel,
                        client.download_stable_release_artifact_for_tag(
                            tag,
                            progress,
                            Some(cancelled.as_ref()),
                        ),
                    )
                    .await
                }
                OtaDownloadKind::PullRequestBuild {
                    number,
                    run_id,
                    head_sha,
                } => {
                    crate::runtime::race_cancel(
                        &job_cancel,
                        client.download_pull_request_build_artifact(
                            *number,
                            *run_id,
                            head_sha,
                            progress,
                            Some(cancelled.as_ref()),
                        ),
                    )
                    .await
                }
                OtaDownloadKind::MainBranchBuild { run_id, head_sha } => {
                    crate::runtime::race_cancel(
                        &job_cancel,
                        client.download_main_branch_build_artifact(
                            *run_id,
                            head_sha,
                            progress,
                            Some(cancelled.as_ref()),
                        ),
                    )
                    .await
                }
            };

            if matches!(download_result, Err(OtaError::Cancelled)) {
                finish_ota_cancelled(&tmp_dir, &deploy_path).await;
                return false;
            }
            match download_result {
                Ok(artifact) => {
                    info!("Download completed, starting deployment");
                    let deploy_result = match artifact {
                        DownloadedArtifact::Bundle(path) => {
                            client.deploy(path, should_cancel).await
                        }
                        DownloadedArtifact::InMemory(bytes) => {
                            client.extract_and_deploy_bytes(bytes, should_cancel).await
                        }
                        DownloadedArtifact::Zipped(path) => {
                            client.extract_and_deploy(path, should_cancel).await
                        }
                        DownloadedArtifact::Xz(source) => {
                            client
                                .transcode_and_deploy(source, progress, should_cancel)
                                .await
                        }
                    };

                    if matches!(deploy_result, Err(OtaError::Cancelled)) {
                        finish_ota_cancelled(&tmp_dir, &deploy_path).await;
                        return false;
                    }

                    match deploy_result {
                        Ok(outcome) => {
                            hub2.send((Event::ClearDeferredSuspend).into()).ok();
                            if finish_successful_deploy(&hub2, &install_dir, outcome).await {
                                close_on_drop.disarm();
                                return true;
                            }
                        }
                        Err(e) => {
                            error!(error = %e, "Deployment failed");
                            hub2.send(
                                (Event::Notification(NotificationEvent::Show(
                                    ota_failure_notification(&e, fl!("ota-deployment-failed")),
                                )))
                                .into(),
                            )
                            .ok();
                        }
                    }
                }
                Err(OtaError::Unauthorized) | Err(OtaError::InsufficientScopes(_)) => {
                    tracing::warn!("GitHub token rejected — triggering re-auth");
                    hub2.send((Event::Github(GithubEvent::TokenInvalid)).into())
                        .ok();
                    close_on_drop.disarm();
                }
                Err(e) => {
                    error!(error = %e, "OTA download failed");
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(ota_failure_notification(
                            &e,
                            fl!("ota-download-failed"),
                        ))))
                        .into(),
                    )
                    .ok();
                }
            }
            false
        }
        .instrument(span)
        .await;
        if committed {
            request_ota_reboot(reboot_hub).await;
        }
        unwind_guard.disarm();
    })
}

/// Returns the notification text for a failed OTA step.
///
/// A full filesystem is the failure the user can fix, so it names the
/// directory and the space involved. Every other error shows `fallback`.
fn ota_failure_notification(error: &OtaError, fallback: String) -> String {
    match error {
        OtaError::InsufficientSpace {
            path,
            required_mb,
            available_mb,
        } => insufficient_space_notification(
            &path.display().to_string(),
            *required_mb,
            *available_mb,
        ),
        _ => fallback,
    }
}

fn insufficient_space_notification(path: &str, required: u64, available: u64) -> String {
    fl!(
        "ota-insufficient-space",
        path = path,
        required = required,
        available = available
    )
}

/// Closes the OTA overlay when the download task panics.
///
/// Other failure returns close through [`crate::runtime::DropGuard`]. This runs
/// only from [`crate::runtime::UnwindGuard`] on panic unwind.
fn close_ota_view_after_panic(hub: &Hub, ota_view_id: ViewId) {
    error!("OTA download task panicked");
    hub.send((Event::Close(ota_view_id)).into()).ok();
    hub.send((Event::Notification(NotificationEvent::Show(fl!("ota-download-failed")))).into())
        .ok();
}

/// After a committed OTA install, queues reboot on the hub.
///
/// The final progress event is sent before this runs; the main loop processes
/// hub events in order, so the UI can update before [`Event::Exit`] is handled.
/// Exit markers are written in [`AppDevice::on_shutdown`] when the reboot event
/// is handled.
async fn request_ota_reboot(hub: Hub) {
    if hub.send((Event::Exit(ExitStatus::Reboot)).into()).is_err() {
        tracing::warn!("hub closed after OTA commit");
    }
}

impl OtaView {
    #[inline]
    async fn on_select_default_branch(
        &mut self,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let kind = OtaDownloadKind::DefaultBranch;
        let pending = PendingDownload::Download(kind.clone());
        if !self.require_github_token(pending, hub, rq, context) {
            return true;
        }
        self.pending_download = Some(PendingDownload::Download(kind.clone()));
        self.build_progress_screen(&kind.progress_label(0), context);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
        self.start_artifact_download(kind, hub, context);
        true
    }

    /// Shows the progress screen and starts the stable-release version check.
    ///
    /// The check runs on a view-owned job whose token is raced against every
    /// phase of the request, so removing the overlay — which drops the job —
    /// abandons the request instead of waiting for it to fail or time out.
    #[inline]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, context)))]
    async fn on_select_stable_release(&mut self, hub: &Hub, context: &mut AppContext) -> bool {
        self.pending_download = Some(PendingDownload::StableReleaseCheck);
        self.build_progress_screen(&fl!("ota-downloading-stable-release", percent = 0), context);

        let github_token = self.effective_github_token();
        let hub2 = hub.clone();
        let view_id = self.view_id;
        let wifi_session = context.wifi_session.clone();
        let tmp_dir = context.device.tmp_dir();
        let install_dir = context.device.install_dir();

        // A view-owned job rather than an inline await: the request can sit in
        // the retry middleware for the whole client timeout, and holding the
        // main loop for that would freeze input. The job takes a Wi-Fi lease
        // so the check cannot race a radio teardown, and reports back through
        // the hub.
        self.check_job = Some(crate::runtime::Job::spawn(move |cancel| async move {
            let outcome = crate::runtime::race_cancel(
                &cancel,
                Self::run_stable_release_check(github_token, tmp_dir, install_dir, wifi_session),
            )
            .await;
            if cancel.is_cancelled() {
                return;
            }
            match outcome {
                Ok((outcome, tag)) => {
                    hub2.send((Event::StableReleaseChecked { outcome, tag }).into())
                        .ok();
                }
                Err(error) => {
                    tracing::error!(error = %error, "Failed to check for updates");
                    hub2.send((Event::Close(view_id)).into()).ok();
                    hub2.send(
                        (Event::Notification(NotificationEvent::Show(fl!(
                            "ota-check-updates-failed"
                        ))))
                        .into(),
                    )
                    .ok();
                }
            }
        }));

        true
    }

    /// Applies the result the version-check job reported back through the hub.
    fn on_stable_release_check(
        &mut self,
        outcome: StableReleaseCheckOutcome,
        tag: String,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        self.check_job = None;
        let view_id = self.view_id;
        let notify = |message: &str| {
            hub.send((Event::Close(view_id)).into()).ok();
            hub.send((Event::Notification(NotificationEvent::Show(message.to_string()))).into())
                .ok();
        };

        match outcome {
            StableReleaseCheckOutcome::Older => {
                tracing::info!("Remote version is newer - proceeding with download");
                let kind = OtaDownloadKind::StableRelease { tag };
                self.pending_download = Some(PendingDownload::Download(kind.clone()));
                self.build_progress_screen(&kind.progress_label(0), context);
                rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
                self.start_artifact_download(kind, hub, context);
            }
            StableReleaseCheckOutcome::Equal => {
                self.pending_download = None;
                tracing::info!("Current version equals remote version - already latest");
                notify(&fl!("ota-already-latest"));
            }
            StableReleaseCheckOutcome::Newer => {
                self.pending_download = None;
                tracing::info!("Current version is newer than remote version");
                notify(&fl!("ota-version-newer"));
            }
            StableReleaseCheckOutcome::Incomparable => {
                self.pending_download = None;
                tracing::warn!("Cannot compare versions - divergent branches");
                notify(&fl!("ota-cannot-compare-versions"));
            }
        }
        true
    }

    /// Fetches the latest stable release and compares it with the running build.
    ///
    /// Returns the comparison, or the failure that stopped it. Takes a Wi-Fi lease
    /// for the duration so the check cannot run against a radio that is going away.
    async fn run_stable_release_check(
        github_token: Option<SecretString>,
        tmp_dir: std::path::PathBuf,
        install_dir: std::path::PathBuf,
        wifi_session: Arc<WifiSession>,
    ) -> Result<(StableReleaseCheckOutcome, String), crate::ota::OtaError> {
        let _wifi = wifi_session
            .acquire("ota-version-check")
            .await
            .map_err(|e| crate::ota::OtaError::Api(e.to_string()))?;

        let github = GithubClient::new(github_token)
            .map_err(|e| crate::ota::OtaError::Api(e.to_string()))?;
        let client = OtaClient::new(github, tmp_dir, install_dir);
        let (tag, comparison) = client.stable_release().await?;

        tracing::info!(comparison = ?comparison, tag, "Compared versions");

        let outcome = match comparison {
            VersionComparison::Equal => StableReleaseCheckOutcome::Equal,
            VersionComparison::Newer => StableReleaseCheckOutcome::Newer,
            VersionComparison::Older => StableReleaseCheckOutcome::Older,
            VersionComparison::Incomparable => StableReleaseCheckOutcome::Incomparable,
        };
        Ok((outcome, tag))
    }

    #[inline]
    async fn on_show_pr_input(
        &mut self,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if !self.require_github_token(PendingDownload::PrInputPending, hub, rq, context) {
            return true;
        }
        self.build_pr_input_screen(context);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        self.toggle_keyboard(true, hub, rq, context);
        hub.send((Event::Focus(Some(ViewId::Ota(OtaViewId::PrInput)))).into())
            .ok();
        true
    }

    /// Updates the progress label and bar from an [`Event::OtaDownloadProgress`].
    ///
    /// Hides the Cancel button when `cancelable` is `false`, indicating the
    /// update has been committed to disk.
    #[inline]
    fn on_download_progress(
        &mut self,
        label: &str,
        percent: u8,
        cancelable: bool,
        rq: &mut RenderQueue,
    ) -> bool {
        if !cancelable {
            self.download_committed = true;
            self.hide_cancel_button(rq);
        }

        if let Some(idx) = self.status_label_index {
            if let Some(child) = self.children.get_mut(idx) {
                if let Some(lbl) = child.downcast_mut::<Label>() {
                    lbl.update(label, rq);
                }
            }
        }

        if percent == 100 && !cancelable {
            if let Some(idx) = self.progress_bar_index.take()
                && let Some(child) = self.children.get(idx)
            {
                let bar_rect = *child.rect();
                self.children.remove(idx);
                self.shift_child_indices_after_remove(idx);
                rq.add(RenderData::expose(bar_rect, UpdateMode::Gui));
            }
        } else if let Some(idx) = self.progress_bar_index {
            if let Some(child) = self.children.get_mut(idx) {
                if let Some(bar) = child.downcast_mut::<ProgressBar>() {
                    bar.update(percent, rq);
                }
            }
        }

        true
    }

    #[inline]
    async fn on_device_auth_complete(
        &mut self,
        token: &secrecy::SecretString,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        tracing::info!("Device auth complete, saving token");

        if let Err(e) = TokenStore::new(&context.database, &context.encryption)
            .save(token)
            .await
        {
            tracing::error!(error = %e, "Failed to save GitHub token");
        }

        self.auth.set_saved(token.clone());

        match self.pending_download.take() {
            Some(PendingDownload::Download(kind)) => {
                self.pending_download = Some(PendingDownload::Download(kind.clone()));
                self.build_progress_screen(&kind.progress_label(0), context);
                rq.add(RenderData::new(self.id, self.rect, UpdateMode::Full));
                self.start_artifact_download(kind, hub, context);
            }
            Some(PendingDownload::PrInputPending) => {
                self.build_pr_input_screen(context);
                rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
                self.toggle_keyboard(true, hub, rq, context);
                hub.send((Event::Focus(Some(ViewId::Ota(OtaViewId::PrInput)))).into())
                    .ok();
            }
            Some(PendingDownload::StableReleaseCheck) => {
                self.on_select_stable_release(hub, context).await;
            }
            None => {}
        }

        true
    }

    #[inline]
    async fn on_token_invalid(
        &mut self,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        match self.auth.reject_effective() {
            Some(device_flow::AuthOrigin::Environment) => {
                tracing::warn!("GH_TOKEN rejected — ignoring it for this session");
                if self.auth.effective().is_some() {
                    self.resume_pending_download(hub, context).await;
                    return true;
                }
            }
            Some(device_flow::AuthOrigin::Saved) => {
                tracing::warn!("Saved GitHub token is invalid — clearing and re-authenticating");
                if let Err(e) = TokenStore::new(&context.database, &context.encryption)
                    .delete()
                    .await
                {
                    tracing::error!(error = %e, "Failed to delete stale token");
                }
            }
            None => {
                tracing::warn!("GitHub token rejected with no token loaded");
            }
        }

        self.download_in_progress = false;
        self.download_committed = false;

        let auth_view = DeviceAuthView::new(hub, context);
        self.children.push(Box::new(auth_view) as Box<dyn View>);
        rq.add(RenderData::new(self.id, self.rect, UpdateMode::Gui));
        true
    }

    #[inline]
    fn on_device_auth_expired(&mut self, hub: &Hub) -> bool {
        tracing::warn!("Device flow code expired");
        self.pending_download = None;
        hub.send((Event::Notification(NotificationEvent::Show(fl!("ota-auth-timed-out")))).into())
            .ok();
        hub.send((Event::Close(self.view_id)).into()).ok();
        true
    }

    #[inline]
    fn on_device_auth_error(&mut self, msg: &str, hub: &Hub) -> bool {
        tracing::error!(error = %msg, "Device flow error");
        self.pending_download = None;
        hub.send((Event::Notification(NotificationEvent::Show(fl!("ota-auth-error")))).into())
            .ok();
        hub.send((Event::Close(self.view_id)).into()).ok();
        true
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for OtaView {}

#[async_trait::async_trait(?Send)]
impl View for OtaView {
    fn stop_jobs(&self) {
        if self.download_in_progress {
            self.cancel_download();
        }
        if let Some(job) = &self.check_job {
            job.cancel();
        }
    }

    fn take_background_jobs(&mut self, jobs: &mut Vec<crate::runtime::Job>) {
        if let Some(job) = self.download_job.take() {
            jobs.push(job);
        }
        if let Some(job) = self.check_job.take() {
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
            Event::Select(EntryId::Ota(OtaEntryId::DefaultBranch)) => {
                self.on_select_default_branch(hub, rq, context).await
            }
            Event::Select(EntryId::Ota(OtaEntryId::StableRelease)) => {
                self.on_select_stable_release(hub, context).await
            }
            Event::Show(ViewId::Ota(OtaViewId::PrInput)) => {
                self.on_show_pr_input(hub, rq, context).await
            }
            Event::Focus(None) => {
                self.toggle_keyboard(false, hub, rq, context);
                true
            }
            Event::Focus(Some(ViewId::Ota(_))) => true,
            Event::Submit(ViewId::Ota(OtaViewId::PrInput), text) => {
                self.toggle_keyboard(false, hub, rq, context);
                let text = text.clone();
                self.handle_pr_submission(&text, hub, rq, context).await;
                true
            }
            Event::Gesture(GestureEvent::Tap(center)) => {
                self.handle_outside_tap(*center, context, hub, rq);
                true
            }
            Event::Close(id) if *id == self.view_id => self.on_close_during_download(rq),
            Event::OtaDownloadProgress {
                label,
                percent,
                cancelable,
            } => self.on_download_progress(label, *percent, *cancelable, rq),
            Event::Github(GithubEvent::DeviceAuthComplete(token)) => {
                self.on_device_auth_complete(token, hub, rq, context).await
            }
            Event::Github(GithubEvent::TokenInvalid) => {
                self.on_token_invalid(hub, rq, context).await
            }
            Event::Github(GithubEvent::DeviceAuthExpired) => self.on_device_auth_expired(hub),
            Event::Github(GithubEvent::DeviceAuthError(msg)) => self.on_device_auth_error(msg, hub),
            Event::StableReleaseChecked { outcome, tag } => {
                self.on_stable_release_check(outcome.clone(), tag.clone(), hub, rq, context)
            }
            _ => false,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _context, _rect), fields(rect = ?_rect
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

    fn view_id(&self) -> Option<ViewId> {
        Some(self.view_id)
    }

    fn resize(
        &mut self,
        _rect: Rectangle,
        _hub: &Hub,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) {
    }
}

#[cfg(test)]
#[expect(deprecated)]
mod tests {
    use super::*;
    use crate::context::test_helpers::{create_test_context, create_test_context_from_device};
    use crate::device::test_device::TestDevice;
    use crate::view::handle_event;
    use crate::view::keyboard::Keyboard;
    use std::collections::VecDeque;

    async fn create_ota_view(context: &mut AppContext) -> OtaView {
        OtaView::new(context).await
    }

    /// A minimal parent view that mimics Home/Reader keyboard behavior.
    ///
    /// When it receives `Event::Focus(Some(_))`, it inserts a Keyboard
    /// child — exactly like Home and Reader do. This lets us assert that
    /// the OtaView prevents the focus event from reaching the parent.
    struct FakeParentView {
        id: Id,
        rect: Rectangle,
        children: Vec<Box<dyn View>>,
    }

    impl FakeParentView {
        fn new(rect: Rectangle) -> Self {
            FakeParentView {
                id: ID_FEEDER.next(),
                rect,
                children: Vec::new(),
            }
        }

        fn has_keyboard(&self) -> bool {
            self.children
                .iter()
                .any(|c| c.downcast_ref::<Keyboard>().is_some())
        }
    }

    #[expect(deprecated)]
    impl crate::view::LegacyView for FakeParentView {}

    #[async_trait::async_trait(?Send)]
    impl View for FakeParentView {
        async fn handle_event(
            &mut self,
            evt: &Event,
            _hub: &Hub,
            _bus: &mut Bus,
            _rq: &mut RenderQueue,
            context: &mut AppContext,
        ) -> bool {
            match *evt {
                Event::Focus(Some(_)) => {
                    let mut kb_rect = rect![
                        self.rect.min.x,
                        self.rect.max.y - 300,
                        self.rect.max.x,
                        self.rect.max.y - 66
                    ];
                    let keyboard = Keyboard::new(&mut kb_rect, false, context);
                    self.children.push(Box::new(keyboard) as Box<dyn View>);
                    true
                }
                _ => false,
            }
        }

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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_ota_view_consumes_own_focus_event() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let focus_evt = Event::Focus(Some(ViewId::Ota(OtaViewId::PrInput)));
        let handled = ota
            .handle_event(&focus_evt, &hub, &mut bus, &mut rq, &mut context)
            .await;

        assert!(
            handled,
            "OtaView must consume focus events for its own ViewIds"
        );
        assert!(bus.is_empty(), "Focus event must not leak to parent bus");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_ota_view_does_not_consume_foreign_focus_event() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let focus_evt = Event::Focus(Some(ViewId::HomeSearchInput));
        let handled = ota
            .handle_event(&focus_evt, &hub, &mut bus, &mut rq, &mut context)
            .await;

        assert!(
            !handled,
            "OtaView must not consume focus events for other ViewIds"
        );
    }

    /// Simulates the full event dispatch chain when OtaView shows the PR
    /// input screen.
    ///
    /// The `Event::Show` handler sends `Event::Focus(Some(Ota(PrInput)))`
    /// to the hub. We drain the hub and dispatch each event through the
    /// view tree — just like the main loop does — and assert that the
    /// parent never inserts a keyboard child.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_progress_screen_shows_cancel_button() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;

        let label = OtaDownloadKind::DefaultBranch.progress_label(0);
        ota.build_progress_screen(&label, &mut context);

        let cancel_idx = ota
            .cancel_button_index
            .expect("progress screen must include a cancel button");
        assert!(
            ota.children[cancel_idx].downcast_ref::<Button>().is_some(),
            "cancel child must be a Button"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_cancel_during_download_shows_canceling_label() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let mut rq = RenderQueue::new();

        let label = OtaDownloadKind::DefaultBranch.progress_label(0);
        ota.build_progress_screen(&label, &mut context);
        ota.begin_download();

        assert!(ota.on_close_during_download(&mut rq));
        assert!(ota.cancelled.is_cancelled());

        let cancel_idx = ota
            .cancel_button_index
            .expect("cancel button stays until worker finishes");
        let button = ota.children[cancel_idx]
            .downcast_ref::<Button>()
            .expect("cancel child");
        assert_eq!(button.text_for_test(), fl!("ota-download-canceling"));
        assert!(!rq.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_shift_child_indices_after_remove_updates_cancel_button_index() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;

        let label = OtaDownloadKind::DefaultBranch.progress_label(0);
        ota.build_progress_screen(&label, &mut context);

        assert_eq!(ota.progress_bar_index, Some(2));
        assert_eq!(ota.cancel_button_index, Some(3));

        ota.progress_bar_index = None;
        ota.shift_child_indices_after_remove(2);

        assert_eq!(ota.cancel_button_index, Some(2));
        assert_eq!(ota.status_label_index, Some(1));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_close_during_download_sets_cancel_flag() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        ota.begin_download();
        assert!(!ota.cancelled.is_cancelled());

        let handled = ota
            .handle_event(
                &Event::Close(ota.view_id),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(handled);
        assert!(ota.cancelled.is_cancelled());
        assert!(ota.download_in_progress);
    }

    /// Reports when the request future a test raced has been dropped.
    struct DroppedRequest(Option<tokio::sync::oneshot::Sender<()>>);

    impl Drop for DroppedRequest {
        fn drop(&mut self) {
            if let Some(dropped) = self.0.take() {
                dropped.send(()).ok();
            }
        }
    }

    /// A cancel during the API phase must not wait for the request.
    ///
    /// Scope verification, artifact lookup and the version check all sit in
    /// the retry middleware for the whole client timeout, so the raced future
    /// stands in for a request that is cancelled mid-flight and then keeps
    /// hanging. Without the race the wait would last the full timeout.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_during_the_api_phase_does_not_wait_for_the_request() {
        use std::time::Duration;

        let cancelled = Arc::new(CancelFlag::new());
        let token = cancelled.cancellation_token();
        let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();

        let request = {
            let cancelled = Arc::clone(&cancelled);
            async move {
                let _dropped = DroppedRequest(Some(dropped_tx));
                tokio::time::sleep(Duration::from_millis(50)).await;
                cancelled.request_cancel();
                tokio::time::sleep(Duration::from_secs(24)).await;
                Ok(7_u32)
            }
        };

        let outcome = tokio::time::timeout(
            Duration::from_secs(2),
            crate::runtime::race_cancel(&token, request),
        )
        .await
        .expect("cancel must not wait out the request timeout");

        assert!(matches!(outcome, Err(OtaError::Cancelled)));
        dropped_rx
            .await
            .expect("the in-flight request must be dropped, not awaited");
    }

    /// A cancelled download deletes the partial artifact. The overlay close is
    /// the job's [`crate::runtime::DropGuard`], not this cleanup.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelled_download_removes_the_partial_artifact() {
        let tmp = tempfile::Builder::new()
            .prefix("cadmus-ota-cancel-")
            .tempdir()
            .expect("tempdir");
        let deploy_path = tmp.path().join("KoboRoot.tgz");
        let partial = tmp.path().join("cadmus-ota-42.zip");
        std::fs::write(&partial, b"partial").unwrap();

        finish_ota_cancelled(tmp.path(), &deploy_path).await;

        assert!(
            !partial.exists(),
            "a cancelled download must leave no partial artifact"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_close_after_commit_does_not_cancel() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        ota.begin_download();
        ota.download_committed = true;

        let handled = ota
            .handle_event(
                &Event::Close(ota.view_id),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;

        assert!(!handled);
        assert!(!ota.cancelled.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_progress_non_cancelable_hides_cancel_and_marks_committed() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let mut rq = RenderQueue::new();

        let label = OtaDownloadKind::DefaultBranch.progress_label(50);
        ota.build_progress_screen(&label, &mut context);
        ota.begin_download();
        let cancel_idx = ota.cancel_button_index.expect("cancel button");

        let handled = ota.on_download_progress("Installing…", 90, false, &mut rq);

        assert!(handled);
        assert!(ota.download_committed);
        assert!(ota.cancel_button_index.is_none());
        assert!(
            ota.children
                .get(cancel_idx)
                .and_then(|c| c.downcast_ref::<Button>())
                .is_none(),
            "cancel button child must be removed"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_progress_100_cancelable_keeps_bar_for_decompression() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let mut rq = RenderQueue::new();

        let label = OtaDownloadKind::DefaultBranch.progress_label(0);
        ota.build_progress_screen(&label, &mut context);
        assert_eq!(ota.progress_bar_index, Some(2));
        assert_eq!(ota.cancel_button_index, Some(3));

        let handled = ota.on_download_progress("Decompressing 0%", 100, true, &mut rq);
        assert!(handled);
        assert_eq!(ota.progress_bar_index, Some(2));

        ota.on_download_progress("Decompressing 10%", 10, true, &mut rq);
        assert!(ota.children[2].downcast_ref::<ProgressBar>().is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_progress_100_then_hide_cancel_does_not_panic() {
        let mut context = create_test_context().await;
        let mut ota = create_ota_view(&mut context).await;
        let mut rq = RenderQueue::new();

        let label = OtaDownloadKind::DefaultBranch.progress_label(0);
        ota.build_progress_screen(&label, &mut context);
        ota.on_download_progress("Done", 100, true, &mut rq);
        ota.on_download_progress("Installing…", 100, false, &mut rq);

        assert!(ota.download_committed);
        assert!(ota.cancel_button_index.is_none());
        assert!(ota.progress_bar_index.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_parent_keyboard_not_shown_when_ota_focuses_input() {
        crate::crypto::init_crypto_provider();

        let mut context = create_test_context().await;
        crate::context::test_helpers::load_test_dictionaries(&mut context).await;

        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let mut parent = FakeParentView::new(rect![0, 0, 600, 800]);
        let mut ota = create_ota_view(&mut context).await;
        ota.auth
            .set_saved(SecretString::from("test-token".to_owned()));
        parent.children.push(Box::new(ota) as Box<dyn View>);

        assert!(
            !parent.has_keyboard(),
            "Parent must not have keyboard before focus"
        );

        let show_evt = Event::Show(ViewId::Ota(OtaViewId::PrInput));
        handle_event(
            &mut parent,
            &show_evt,
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut emitted_focus = false;
        while let Ok(message) = rx.try_recv() {
            let (evt, _) = message.into_parts();
            if matches!(&evt, Event::Focus(Some(ViewId::Ota(OtaViewId::PrInput)))) {
                emitted_focus = true;
            }
            handle_event(&mut parent, &evt, &hub, &mut bus, &mut rq, &mut context).await;
        }

        assert!(
            emitted_focus,
            "OtaView must emit a focus event for its PR input screen"
        );
        assert!(
            !parent.has_keyboard(),
            "Parent keyboard must not be shown — OtaView should consume its own focus event"
        );
    }

    #[test]
    fn test_unwind_guard_closes_view_on_unwind() {
        let (hub, mut rx) = crate::view::hub_channel();
        let view_id = ViewId::Ota(OtaViewId::Main);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = crate::runtime::UnwindGuard::arm(move || {
                close_ota_view_after_panic(&hub, view_id);
            });
            panic!("download task");
        }));
        assert!(result.is_err());

        let close = rx.try_recv().expect("close");
        assert!(matches!(close.event, Event::Close(id) if id == view_id));
        let note = rx.try_recv().expect("notification");
        assert!(matches!(
            note.event,
            Event::Notification(NotificationEvent::Show(text))
                if text == fl!("ota-download-failed")
        ));
    }

    #[test]
    fn insufficient_space_notification_names_the_path_and_sizes() {
        let error = OtaError::InsufficientSpace {
            path: std::path::PathBuf::from("/mnt/onboard/.kobo"),
            required_mb: 140,
            available_mb: 90,
        };

        let text = ota_failure_notification(&error, fl!("ota-download-failed"));

        assert_eq!(
            text,
            fl!(
                "ota-insufficient-space",
                path = "/mnt/onboard/.kobo",
                required = 140_u64,
                available = 90_u64
            )
        );
        assert_ne!(text, fl!("ota-download-failed"));
    }

    #[test]
    fn other_errors_keep_the_fallback_notification() {
        let text = ota_failure_notification(&OtaError::NoToken, fl!("ota-download-failed"));

        assert_eq!(text, fl!("ota-download-failed"));
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_after_commit_still_requests_reboot() {
        use cadmus_http::CancelFlag;
        use std::time::Duration;

        let flag = CancelFlag::new();
        assert!(flag.try_commit());
        flag.request_cancel();
        assert!(!flag.is_cancelled());

        let (hub, mut rx) = crate::view::hub_channel();
        let job = crate::runtime::Job::spawn(move |_| request_ota_reboot(hub));
        crate::runtime::finish_within_deadline(vec![job], Duration::from_secs(5)).await;

        let message = rx.try_recv().expect("reboot request");
        assert!(matches!(message.event, Event::Exit(ExitStatus::Reboot)));
    }

    /// An install that is still finishing when shutdown starts is joined, and
    /// the reboot it queues survives the drain.
    ///
    /// The overlay owns the download job, so shutdown reaches it through
    /// [`View::stop_jobs`] and [`View::take_background_jobs`]. Cancellation
    /// loses once the deploy has committed, so the job runs on while the main
    /// loop is already breaking and only the post-join drain can turn its
    /// [`Event::Exit`] into the reboot.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_committed_install_still_running_at_shutdown_is_joined_then_rebooted() {
        use std::time::Duration;

        let (hub, mut rx) = crate::view::hub_channel();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let mut view = ota_view_with_jobs(None, None);
        let cancelled = Arc::clone(&view.cancelled);
        let job_flag = Arc::clone(&cancelled);
        view.download_job = Some(crate::runtime::Job::with_token(
            cancelled.cancellation_token(),
            move |_| async move {
                assert!(
                    job_flag.try_commit(),
                    "the deploy must commit before shutdown"
                );
                started_tx.send(()).expect("signal deploy commit");
                release_rx
                    .await
                    .expect("wait for the committed deploy to finish");
                request_ota_reboot(hub).await;
            },
        ));

        tokio::time::timeout(Duration::from_secs(5), started_rx)
            .await
            .expect("download job must reach its commit point")
            .expect("deploy commit signal");

        crate::view::cancel_view_jobs(&view);
        assert!(
            !cancelled.is_cancelled(),
            "shutdown must not cancel a committed install"
        );
        let mut jobs = Vec::new();
        crate::view::take_view_jobs(&mut view, &mut jobs);
        assert_eq!(
            jobs.len(),
            1,
            "the overlay's download job must reach the shutdown drain"
        );

        let mut drain = Box::pin(crate::runtime::finish_within_deadline(
            jobs,
            crate::runtime::SHUTDOWN_DEADLINE,
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(300), drain.as_mut())
                .await
                .is_err(),
            "drain returned while the committed install was still finishing"
        );
        let premature: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|message| message.event)
            .collect();
        assert!(
            !premature
                .iter()
                .any(|event| matches!(event, Event::Exit(ExitStatus::Reboot))),
            "reboot must not be visible before the download job is joined"
        );

        release_tx.send(()).expect("release the committed deploy");
        let exceeded = tokio::time::timeout(Duration::from_secs(5), drain)
            .await
            .expect("drain must finish within the deadline");
        assert!(
            !exceeded,
            "the committed install must finish within the shutdown deadline"
        );

        let drained: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|message| message.event)
            .collect();
        assert!(
            drained
                .iter()
                .any(|event| matches!(event, Event::Exit(ExitStatus::Reboot))),
            "the drain must replay the reboot the committed install queued"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropping_the_overlay_cancels_its_download_job() {
        let job = crate::runtime::Job::spawn(|token| async move {
            token.cancelled().await;
        });
        let view = ota_view_with_jobs(Some(job), None);
        view.stop_jobs();
        drop(view);
    }

    /// The version check holds a Wi-Fi lease and posts to the hub, so shutdown
    /// must cancel and collect it exactly like the download job.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_jobs_cancels_the_version_check_job() {
        let check = crate::runtime::Job::spawn(|token| async move {
            token.cancelled().await;
        });
        let view = ota_view_with_jobs(None, Some(check));
        view.stop_jobs();
        drop(view);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn take_background_jobs_collects_both_jobs() {
        let download = crate::runtime::Job::spawn(|token| async move {
            token.cancelled().await;
        });
        let check = crate::runtime::Job::spawn(|token| async move {
            token.cancelled().await;
        });
        let mut view = ota_view_with_jobs(Some(download), Some(check));

        let mut jobs = Vec::new();
        view.take_background_jobs(&mut jobs);

        assert_eq!(jobs.len(), 2, "both view-owned jobs must be joined");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn show_ota_view_for_starts_the_exact_target_without_a_dialog() {
        let install = tempfile::tempdir().expect("tempdir");
        let mut device = TestDevice::new();
        device.set_install_root(install.path());
        let mut context = create_test_context_from_device(device).await;
        context.online = true;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        let mut parent = FakeParentView::new(rect![0, 0, 600, 800]);

        let target = OtaDownloadKind::PullRequestBuild {
            number: 42,
            run_id: 100,
            head_sha: "cafebabe".to_owned(),
        };

        assert!(show_ota_view_for(target.clone(), &mut parent, &hub, &mut rq, &mut context).await);

        let ota = parent
            .children
            .iter_mut()
            .find_map(|child| child.downcast_mut::<OtaView>())
            .expect("show_ota_view_for must add an OtaView");
        assert!(
            !ota.children
                .iter()
                .any(|child| child.downcast_ref::<Dialog>().is_some()),
            "the source dialog must not be shown for an exact target"
        );
        assert_eq!(
            ota.pending_download,
            Some(PendingDownload::Download(target.clone()))
        );

        if ota.download_job.is_none() {
            ota.on_device_auth_complete(
                &SecretString::from("test-token"),
                &hub,
                &mut rq,
                &mut context,
            )
            .await;
        }

        assert_eq!(ota.started_kind, Some(target));
        assert!(
            ota.download_job.is_some(),
            "the exact target must start a download job"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sign_in_rejection_resumes_the_same_exact_target() {
        let install = tempfile::tempdir().expect("tempdir");
        let mut device = TestDevice::new();
        device.set_install_root(install.path());
        let mut context = create_test_context_from_device(device).await;
        context.online = true;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let target = OtaDownloadKind::MainBranchBuild {
            run_id: 77,
            head_sha: "deadbeefdeadbeef".to_owned(),
        };

        let mut ota = create_ota_view(&mut context).await;
        ota.auth = device_flow::ResolvedAuth::empty();
        ota.auth.set_saved(SecretString::from("stale-token"));
        ota.start_target_download(target.clone(), &hub, &mut rq, &mut context);
        assert_eq!(ota.started_kind, Some(target.clone()));

        let handled = ota
            .handle_event(
                &Event::Github(GithubEvent::TokenInvalid),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
        assert!(handled);
        assert_eq!(
            ota.pending_download,
            Some(PendingDownload::Download(target.clone())),
            "the rejected target must stay pending"
        );
        assert!(
            ota.children
                .iter()
                .any(|child| child.downcast_ref::<DeviceAuthView>().is_some()),
            "a rejected token must show the device auth view"
        );

        ota.handle_event(
            &Event::Github(GithubEvent::DeviceAuthComplete(SecretString::from(
                "fresh-token",
            ))),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert_eq!(
            ota.started_kind,
            Some(target),
            "the resumed download must use the byte-identical target"
        );
    }

    fn ota_view_with_jobs(
        download_job: Option<crate::runtime::Job>,
        check_job: Option<crate::runtime::Job>,
    ) -> OtaView {
        OtaView {
            id: 0,
            rect: rect![0, 0, 1, 1],
            children: Vec::new(),
            view_id: ViewId::Ota(OtaViewId::Main),
            auth: crate::github::device_flow::ResolvedAuth::empty(),
            keyboard_index: None,
            pending_download: None,
            status_label_index: None,
            progress_bar_index: None,
            cancel_button_index: None,
            cancelled: Arc::new(cadmus_http::CancelFlag::new()),
            download_in_progress: true,
            download_committed: false,
            download_job,
            check_job,
            started_kind: None,
        }
    }
}
