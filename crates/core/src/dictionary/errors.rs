//! Errors for the Dict dictionary crate.
use std::error;

use thiserror::Error;

/// Error type, representing the errors which can be returned by the libdict library.
///
/// This enum represents a handful of custom errors and wraps `io:::Error` and
/// `string::FromUtf8Error`.
#[derive(Debug)]
pub enum DictError {
    /// Invalid character, e.g. within the index file; the error contains the erroneous character,
    /// and optionally line and position.
    InvalidCharacter(char, Option<usize>, Option<usize>),
    /// Occurs whenever a line in an index file misses a column.
    MissingColumnInIndex(usize),
    /// Invalid file format, contains an explanation an optional path to the
    /// file with the invalid file format.
    InvalidFileFormat(String, Option<String>),
    /// This reports a malicious / malformed index file, which requests a buffer which is too large.
    MemoryError,
    /// This reports words which are not present in the dictionary.
    WordNotFound(String),
    /// A wrapped io::Error.
    IoError(::std::io::Error),
    /// A wrapped Utf8Error.
    Utf8Error(::std::string::FromUtf8Error),
    /// Errors thrown by the flate2 crate - not really descriptive errors, though.
    DeflateError(flate2::DecompressError),
}

impl ::std::fmt::Display for DictError {
    fn fmt(&self, f: &mut ::std::fmt::Formatter) -> ::std::fmt::Result {
        match *self {
            DictError::IoError(ref e) => e.fmt(f),
            DictError::Utf8Error(ref e) => e.fmt(f),
            DictError::DeflateError(ref err) => write!(
                f,
                "Error while using \
                        the flate2 crate: {:?}",
                err
            ),
            DictError::MemoryError => write!(f, "not enough memory available"),
            DictError::WordNotFound(ref word) => write!(f, "Word not found: {}", word),
            DictError::InvalidCharacter(ref ch, ref line, ref pos) => {
                let mut ret = write!(f, "Invalid character {}", ch);
                if let Some(ln) = *line {
                    ret = write!(f, " on line {}", ln);
                }
                if let Some(pos) = *pos {
                    ret = write!(f, " at position {}", pos);
                }
                ret
            }
            DictError::MissingColumnInIndex(ref lnum) => write!(
                f,
                "line {}: not \
                    enough <tab>-separated columns found, expected at least 3",
                lnum
            ),
            DictError::InvalidFileFormat(ref explanation, ref path) => write!(
                f,
                "{}{}",
                path.clone().unwrap_or_else(String::new),
                explanation
            ),
        }
    }
}

impl error::Error for DictError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            DictError::IoError(ref err) => err.source(),
            DictError::Utf8Error(ref err) => err.source(),
            _ => None,
        }
    }
}

// Allow seamless coercion from::Error.
impl From<::std::io::Error> for DictError {
    fn from(err: ::std::io::Error) -> DictError {
        DictError::IoError(err)
    }
}

impl From<::std::string::FromUtf8Error> for DictError {
    fn from(err: ::std::string::FromUtf8Error) -> DictError {
        DictError::Utf8Error(err)
    }
}

impl From<flate2::DecompressError> for DictError {
    fn from(err: flate2::DecompressError) -> DictError {
        DictError::DeflateError(err)
    }
}

/// Errors shared by source checks, downloads, unpacking and installation.
#[derive(Error, Debug)]
pub enum DictionaryError {
    /// The source could not be reached or answered with an HTTP failure.
    #[error("network error: {0}")]
    Network(String),

    /// A downloaded catalogue or archive is malformed, unreadable or has the
    /// wrong checksum.
    #[error("damaged download: {0}")]
    Damaged(String),

    /// The filesystem cannot hold the dictionary.
    #[error("not enough space: need {required} bytes, {available} bytes available")]
    InsufficientSpace { required: u64, available: u64 },

    /// A file, directory or database operation failed.
    #[error("storage error: {0}")]
    Storage(String),

    /// The install or download was cancelled before it committed.
    #[error("dictionary install cancelled")]
    Cancelled,

    /// The requested source entry, option or installed dictionary does not
    /// exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// Another install for the same dictionary is still running.
    #[error("already running: {0}")]
    AlreadyRunning(String),

    /// Recording the install failed and restoring the previous dictionary also
    /// failed.
    #[error(
        "failed to record dictionary install: {registry}; also failed to restore previous dictionary: {restore}"
    )]
    InstallRecordAndRestore { registry: String, restore: String },

    /// Reconciling the dictionary folders left some entries unprocessed.
    #[error("dictionary reconciliation failed for {count} item(s): {summary}")]
    ReconcileIncomplete { count: usize, summary: String },
}

impl From<crate::http::HttpError> for DictionaryError {
    fn from(error: crate::http::HttpError) -> Self {
        Self::Network(error.to_string())
    }
}

impl From<crate::http::ChunkedDownloadError> for DictionaryError {
    fn from(error: crate::http::ChunkedDownloadError) -> Self {
        match error {
            crate::http::ChunkedDownloadError::Cancelled => Self::Cancelled,
            crate::http::ChunkedDownloadError::Io(error) => Self::Storage(error.to_string()),
            error => Self::Network(error.to_string()),
        }
    }
}

impl From<std::io::Error> for DictionaryError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<sqlx::Error> for DictionaryError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<anyhow::Error> for DictionaryError {
    fn from(error: anyhow::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for DictionaryError {
    fn from(error: serde_json::Error) -> Self {
        Self::Damaged(error.to_string())
    }
}
