//! What the Pull request list shows. The view owns a [`State`] and the
//! component tree is derived from it.

use chrono::{DateTime, Utc};

use crate::github::builds::BuildStatus;
use crate::github::types::PullRequest;
use crate::view::ota::OtaDownloadKind;

/// What the screen is showing.
pub(super) enum State {
    /// No list has arrived yet.
    Loading,
    /// The list did not load.
    Failed(Failure),
    /// The open Pull requests.
    Listed(Listed),
}

/// Why the list did not load, in terms the user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    /// Wi-Fi did not come up.
    Offline,
    /// GitHub did not answer, or answered with something unreadable.
    Unreachable,
    /// GitHub answered with this HTTP status.
    Rejected(u16),
}

/// The loaded list.
pub(super) struct Listed {
    pub entries: Vec<Entry>,
    /// The page to show, kept across rebuilds of the component tree.
    pub page: usize,
    /// The Build the open confirmation box asks about.
    pub confirming: Option<Confirmation>,
}

/// One open Pull request and what is known about its Build.
pub(super) struct Entry {
    pub pull_request: PullRequest,
    pub status: EntryStatus,
}

/// What is known about the Build of an [`Entry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EntryStatus {
    /// The status has not arrived yet.
    Checking,
    /// GitHub reported this status for the entry's head commit.
    Known(BuildStatus),
    /// The status could not be loaded.
    Unavailable,
}

impl Entry {
    /// An entry whose Build status is not known yet.
    pub fn new(pull_request: PullRequest) -> Self {
        Self {
            pull_request,
            status: EntryStatus::Checking,
        }
    }

    /// Whether the Build is running, so its status is worth checking again.
    pub fn is_building(&self) -> bool {
        matches!(
            self.status,
            EntryStatus::Known(BuildStatus::Building { .. })
        )
    }

    /// The Build that can be installed, or `None` when there is none.
    pub fn confirmation(&self) -> Option<Confirmation> {
        let EntryStatus::Known(BuildStatus::Ready { run_id, finished }) = self.status else {
            return None;
        };
        Some(Confirmation {
            number: self.pull_request.number,
            title: self.pull_request.title.clone(),
            author: self.pull_request.author().to_owned(),
            fork: self.pull_request.is_fork(),
            head_sha: self.pull_request.head.sha.clone(),
            run_id,
            finished,
        })
    }
}

/// The exact Build a confirmation box asks about.
///
/// A copy rather than an index into the entries: a reload that finishes while
/// the box is open replaces the entries, and the box must still install the
/// Build it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Confirmation {
    pub number: u32,
    pub title: String,
    pub author: String,
    pub fork: bool,
    pub head_sha: String,
    pub run_id: u64,
    pub finished: Option<DateTime<Utc>>,
}

impl Confirmation {
    /// The download that installs this Build and no other.
    pub fn target(&self) -> OtaDownloadKind {
        OtaDownloadKind::PullRequestBuild {
            number: self.number,
            run_id: self.run_id,
            head_sha: self.head_sha.clone(),
        }
    }
}
