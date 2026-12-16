pub(crate) mod comicinfo;
pub mod djvu;
pub mod epub;
pub mod file_extension;
pub mod html;
pub mod pdf;

mod djvulibre_sys;
pub(crate) mod mupdf_sys;
pub use mupdf_sys::log_mupdf_features;

use self::djvu::DjvuOpener;
use self::epub::EpubDocument;
use self::html::HtmlDocument;
use self::pdf::PdfOpener;
use crate::document::file_extension::FileExtension;
use crate::framebuffer::Pixmap;
use crate::geom::{Boundary, CycleDir};
use crate::metadata::{Annotation, TextAlign};
use crate::settings::INTERNAL_CARD_ROOT;
use crate::version::get_version;
use anyhow::{Error, format_err};
use nix::sys::statvfs;
#[cfg(target_os = "linux")]
use nix::sys::sysinfo;
use percent_encoding::percent_decode_str;
use regex::Regex;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;
use tracing::{error, warn};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

pub const BYTES_PER_PAGE: f64 = 2048.0;

/// A document href, as written by the source that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Href(String);

impl Href {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Percent-decodes the href.
    ///
    /// An [`Href`] always comes from an attribute value the XML parser already
    /// decoded, so expanding character references here would turn a literal
    /// `&amp;` in a file name into `&` and point at the wrong archive entry.
    pub fn decoded(&self) -> String {
        percent_decode_str(&self.0).decode_utf8_lossy().into_owned()
    }
}

impl From<&str> for Href {
    fn from(value: &str) -> Self {
        Href(value.to_string())
    }
}

#[derive(Debug, Clone)]
pub enum Location {
    Exact(usize),
    Previous(usize),
    Next(usize),
    LocalUri(usize, String),
    Uri(String),
}

#[derive(Debug, Clone)]
pub struct BoundedText {
    pub text: String,
    pub rect: Boundary,
    pub location: TextLocation,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TextLocation {
    Static(usize, usize),
    Dynamic(usize),
}

impl TextLocation {
    pub fn location(self) -> usize {
        match self {
            TextLocation::Static(page, _) => page,
            TextLocation::Dynamic(offset) => offset,
        }
    }

    #[inline]
    pub fn min_max(self, other: Self) -> (Self, Self) {
        if self < other {
            (self, other)
        } else {
            (other, self)
        }
    }
}

#[derive(Debug, Clone)]
pub struct TocEntry {
    pub title: String,
    pub location: Location,
    pub index: usize,
    pub children: Vec<TocEntry>,
}

#[derive(Debug, Clone)]
pub struct Neighbors {
    pub previous_page: Option<usize>,
    pub next_page: Option<usize>,
}

pub trait Document: Send + Sync {
    fn dims(&self, index: usize) -> Option<(f32, f32)>;
    fn pages_count(&self) -> usize;

    fn toc(&mut self) -> Option<Vec<TocEntry>>;
    fn chapter<'a>(&mut self, offset: usize, toc: &'a [TocEntry]) -> Option<(&'a TocEntry, f32)>;
    fn chapter_relative<'a>(
        &mut self,
        offset: usize,
        dir: CycleDir,
        toc: &'a [TocEntry],
    ) -> Option<&'a TocEntry>;
    fn words(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)>;
    fn lines(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)>;
    fn links(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)>;
    fn images(&mut self, loc: Location) -> Option<(Vec<Boundary>, usize)>;

    fn pixmap(&mut self, loc: Location, scale: f32, samples: usize) -> Option<(Pixmap, usize)>;
    fn layout(&mut self, width: u32, height: u32, font_size: f32, dpi: u16);
    fn set_font_family(&mut self, family_name: &str, search_path: &str);
    fn set_margin_width(&mut self, width: i32);
    fn set_text_align(&mut self, text_align: TextAlign);
    fn set_line_height(&mut self, line_height: f32);
    fn set_hyphen_penalty(&mut self, hyphen_penalty: i32);
    fn set_stretch_tolerance(&mut self, stretch_tolerance: f32);
    fn set_ignore_document_css(&mut self, ignore: bool);

    fn title(&self) -> Option<String>;
    fn author(&self) -> Option<String>;
    fn metadata(&self, key: &str) -> Option<String>;

    fn is_reflowable(&self) -> bool;

    fn has_synthetic_page_numbers(&self) -> bool {
        false
    }

    fn save(&self, _path: &str) -> Result<(), Error> {
        Err(format_err!("this document can't be saved"))
    }

    fn preview_pixmap(&mut self, width: f32, height: f32, samples: usize) -> Option<Pixmap> {
        self.dims(0)
            .and_then(|dims| {
                let scale = (width / dims.0).min(height / dims.1);
                self.pixmap(Location::Exact(0), scale, samples)
            })
            .map(|(pixmap, _)| pixmap)
    }

    fn resolve_location(&mut self, loc: Location) -> Option<usize> {
        if self.pages_count() == 0 {
            return None;
        }

        match loc {
            Location::Exact(index) => {
                if index >= self.pages_count() {
                    None
                } else {
                    Some(index)
                }
            }
            Location::Previous(index) => {
                if index > 0 {
                    Some(index - 1)
                } else {
                    None
                }
            }
            Location::Next(index) => {
                if index < self.pages_count() - 1 {
                    Some(index + 1)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

/// Size of the file at `path` in bytes, or `0` when it cannot be read.
///
/// Used for telemetry only, so a failed metadata call must not stop a document
/// from opening.
fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|meta| meta.len())
        .unwrap_or_default()
}

pub fn file_kind<P: AsRef<Path>>(path: P) -> Option<FileExtension> {
    path.as_ref()
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase)
        .or_else(|| guess_kind(path.as_ref()).ok().map(String::from))
        .and_then(|s| s.parse().ok())
}

/// Sniff the file type by reading magic bytes from the start of `path`.
///
/// # Supported formats
///
/// | Magic bytes | Offset | Format |
/// |-------------|--------|--------|
/// | `PK\x03\x04` + `mimetypeapplication/epub+zip` | 0 / 30 | `epub` |
/// | `%PDF` | 0 | `pdf` |
/// | `AT&T` | 0 | `djvu` |
/// | `RIFF` + `WEBP` | 0 / 8 | `webp` |
///
/// WebP files start with `"RIFF"` and have `"WEBP"` at bytes 8–11.
/// `RIFF` alone is not enough because many non-WebP formats (WAV, AVI, …)
/// are also RIFF containers.
pub fn guess_kind<P: AsRef<Path>>(path: P) -> Result<&'static str, Error> {
    let file = File::open(path.as_ref())?;
    let mut magic = [0; 4];
    file.read_exact_at(&mut magic, 0)?;

    if &magic == b"PK\x03\x04" {
        let mut mime_type = [0; 28];
        file.read_exact_at(&mut mime_type, 30)?;
        if &mime_type == b"mimetypeapplication/epub+zip" {
            return Ok("epub");
        }
    } else if &magic == b"%PDF" {
        return Ok("pdf");
    } else if &magic == b"AT&T" {
        return Ok("djvu");
    } else if &magic == b"RIFF" {
        let mut webp_magic = [0; 4];
        file.read_exact_at(&mut webp_magic, 8)?;
        if &webp_magic == b"WEBP" {
            return Ok("webp");
        }
    }

    Err(format_err!("Unknown file type"))
}

pub trait HumanSize {
    fn human_size(&self) -> String;
}

const SIZE_BASE: f32 = 1024.0;

impl HumanSize for u64 {
    fn human_size(&self) -> String {
        let value = *self as f32;
        let level = (value.max(1.0).log(SIZE_BASE).floor() as usize).min(3);
        let factor = value / (SIZE_BASE).powi(level as i32);
        let precision = level.saturating_sub(1 + factor.log(10.0).floor() as usize);
        format!(
            "{0:.1$} {2}",
            factor,
            precision,
            ['B', 'K', 'M', 'G'][level]
        )
    }
}

pub fn asciify(name: &str) -> String {
    name.nfkd()
        .filter(|&c| !is_combining_mark(c))
        .collect::<String>()
        .replace('œ', "oe")
        .replace('Œ', "Oe")
        .replace('æ', "ae")
        .replace('Æ', "Ae")
        .replace('—', "-")
        .replace('–', "-")
        .replace('’', "'")
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(path, install_dir),
        fields(path = %path.as_ref().display(), bytes = file_size(path.as_ref()))
    )
)]
pub fn open<P: AsRef<Path>>(path: P, install_dir: &Path) -> Option<Box<dyn Document>> {
    let bytes = file_size(path.as_ref());
    tracing::debug!(
        path = %path.as_ref().display(),
        bytes,
        install_dir = %install_dir.display(),
        "Opening document"
    );

    let kind = file_kind(path.as_ref());
    if kind.is_none() {
        warn!(path = %path.as_ref().display(), "Failed to determine file kind");
    }
    kind.and_then(|k| match k {
        FileExtension::Epub => EpubDocument::new(&path, install_dir)
            .map_err(|e| error!(path = %path.as_ref().display(), error = %e, "Failed to open epub document"))
            .map(|d| Box::new(d) as Box<dyn Document>)
            .ok(),
        FileExtension::Html => HtmlDocument::new(&path, install_dir)
            .map_err(|e| error!(path = %path.as_ref().display(), error = %e, "Failed to open html document"))
            .map(|d| Box::new(d) as Box<dyn Document>)
            .ok(),
        FileExtension::Djvu => {
            let opener = DjvuOpener::new();
            if opener.is_none() {
                warn!(path = %path.as_ref().display(), "Failed to create DjvuOpener");
            }
            opener.and_then(|o| {
                let doc = o.open(&path).map(|d| Box::new(d) as Box<dyn Document>);
                if doc.is_none() {
                    warn!(path = %path.as_ref().display(), "DjvuOpener failed to open document");
                }
                doc
            })
        }
        FileExtension::Pdf
        | FileExtension::Jpeg
        | FileExtension::Cbr
        | FileExtension::Cbz
        | FileExtension::Fb2
        | FileExtension::Jpg
        | FileExtension::Mobi
        | FileExtension::Oxps
        | FileExtension::Png
        | FileExtension::Svg
        | FileExtension::Txt
        | FileExtension::Webp
        | FileExtension::Xps
          => {
            let opener = PdfOpener::new();
            if opener.is_none() {
                warn!(path = %path.as_ref().display(), "Failed to create PdfOpener");
            }
            opener.and_then(|mut o| {
                if matches!(k, FileExtension::Mobi | FileExtension::Fb2 | FileExtension::Xps | FileExtension::Txt) {
                    o.load_user_stylesheet();
                }
                o.open(&path)
                    .map_err(|e| warn!(
                        path = %path.as_ref().display(),
                        kind = %k,
                        error = %e,
                        "PdfOpener failed to open document"
                    ))
                    .ok()
                    .map(|d| Box::new(d) as Box<dyn Document>)
            })
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SimpleTocEntry {
    Leaf(String, TocLocation),
    Container(String, TocLocation, Vec<SimpleTocEntry>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TocLocation {
    Exact(usize),
    Uri(String),
}

impl From<TocLocation> for Location {
    fn from(loc: TocLocation) -> Location {
        match loc {
            TocLocation::Exact(n) => Location::Exact(n),
            TocLocation::Uri(uri) => Location::Uri(uri),
        }
    }
}

impl From<&TocEntry> for SimpleTocEntry {
    /// `LocalUri` and positional variants have no direct [`TocLocation`] equivalent;
    /// they fall back to page 0 so the entry is still stored and navigable.
    fn from(entry: &TocEntry) -> SimpleTocEntry {
        let location = match &entry.location {
            Location::Exact(n) => TocLocation::Exact(*n),
            Location::Uri(uri) => TocLocation::Uri(uri.clone()),
            Location::LocalUri(n, _) => TocLocation::Exact(*n),
            _ => TocLocation::Exact(0),
        };

        if entry.children.is_empty() {
            SimpleTocEntry::Leaf(entry.title.clone(), location)
        } else {
            let children = entry.children.iter().map(SimpleTocEntry::from).collect();
            SimpleTocEntry::Container(entry.title.clone(), location, children)
        }
    }
}

pub fn toc_as_html(toc: &[TocEntry], chap_index: usize) -> String {
    let mut buf = "<html>\n\t<head>\n\t\t<title>Table of Contents</title>\n\t\t\
                   <link rel=\"stylesheet\" type=\"text/css\" href=\"css/toc.css\"/>\n\t\
                   </head>\n\t<body>\n"
        .to_string();
    toc_as_html_aux(toc, chap_index, 0, &mut buf);
    buf.push_str("\t</body>\n</html>");
    buf
}

pub fn toc_as_html_aux(toc: &[TocEntry], chap_index: usize, depth: usize, buf: &mut String) {
    buf.push_str(&"\t".repeat(depth + 2));
    buf.push_str("<ul>\n");
    for entry in toc {
        buf.push_str(&"\t".repeat(depth + 3));
        match entry.location {
            Location::Exact(n) => buf.push_str(&format!("<li><a href=\"@{}\">", n)),
            Location::Uri(ref uri) => buf.push_str(&format!("<li><a href=\"@{}\">", uri)),
            _ => buf.push_str("<li><a href=\"#\">"),
        }
        let title = entry.title.replace('<', "&lt;").replace('>', "&gt;");
        if entry.index == chap_index {
            buf.push_str(&format!("<strong>{}</strong>", title));
        } else {
            buf.push_str(&title);
        }
        buf.push_str("</a></li>\n");
        if !entry.children.is_empty() {
            toc_as_html_aux(&entry.children, chap_index, depth + 1, buf);
        }
    }
    buf.push_str(&"\t".repeat(depth + 2));
    buf.push_str("</ul>\n");
}

pub fn annotations_as_html(
    annotations: &[Annotation],
    active_range: Option<(TextLocation, TextLocation)>,
) -> String {
    let mut buf = "<html>\n\t<head>\n\t\t<title>Annotations</title>\n\t\t\
                   <link rel=\"stylesheet\" type=\"text/css\" href=\"css/annotations.css\"/>\n\t\
                   </head>\n\t<body>\n"
        .to_string();
    buf.push_str("\t\t<ul>\n");
    for annot in annotations {
        let mut note = annot.note.replace('<', "&lt;").replace('>', "&gt;");
        let mut text = annot.text.replace('<', "&lt;").replace('>', "&gt;");
        let start = annot.selection[0];
        if active_range.map_or(false, |(first, last)| start >= first && start <= last) {
            if !note.is_empty() {
                note = format!("<b>{}</b>", note);
            }
            text = format!("<b>{}</b>", text);
        }
        if note.is_empty() {
            buf.push_str(&format!(
                "\t\t<li><a href=\"@{}\">{}</a></li>\n",
                start.location(),
                text
            ));
        } else {
            buf.push_str(&format!(
                "\t\t<li><a href=\"@{}\"><i>{}</i> — {}</a></li>\n",
                start.location(),
                note,
                text
            ));
        }
    }
    buf.push_str("\t\t</ul>\n");
    buf.push_str("\t</body>\n</html>");
    buf
}

pub fn bookmarks_as_html(bookmarks: &BTreeSet<usize>, index: usize, synthetic: bool) -> String {
    let mut buf = "<html>\n\t<head>\n\t\t<title>Bookmarks</title>\n\t\t\
                   <link rel=\"stylesheet\" type=\"text/css\" href=\"css/bookmarks.css\"/>\n\t\
                   </head>\n\t<body>\n"
        .to_string();
    buf.push_str("\t\t<ul>\n");
    for bkm in bookmarks {
        let mut text = if synthetic {
            format!("{:.1}", *bkm as f64 / BYTES_PER_PAGE)
        } else {
            format!("{}", bkm + 1)
        };
        if *bkm == index {
            text = format!("<b>{}</b>", text);
        }
        buf.push_str(&format!("\t\t<li><a href=\"@{}\">{}</a></li>\n", bkm, text));
    }
    buf.push_str("\t\t</ul>\n");
    buf.push_str("\t</body>\n</html>");
    buf
}

#[inline]
fn chapter(index: usize, pages_count: usize, toc: &[TocEntry]) -> Option<(&TocEntry, f32)> {
    let mut chap = None;
    let mut chap_index = 0;
    let mut end_index = pages_count;
    chapter_aux(toc, index, &mut chap, &mut chap_index, &mut end_index);
    chap.zip(Some(
        (index - chap_index) as f32 / (end_index - chap_index) as f32,
    ))
}

fn chapter_aux<'a>(
    toc: &'a [TocEntry],
    index: usize,
    chap: &mut Option<&'a TocEntry>,
    chap_index: &mut usize,
    end_index: &mut usize,
) {
    for entry in toc {
        if let Location::Exact(entry_index) = entry.location {
            if entry_index <= index && (chap.is_none() || entry_index > *chap_index) {
                *chap = Some(entry);
                *chap_index = entry_index;
            }
            if entry_index > index && entry_index < *end_index {
                *end_index = entry_index;
            }
        }
        chapter_aux(&entry.children, index, chap, chap_index, end_index);
    }
}

#[inline]
fn chapter_relative(index: usize, dir: CycleDir, toc: &[TocEntry]) -> Option<&TocEntry> {
    let chap = chapter(index, usize::MAX, toc).map(|(c, _)| c);

    match dir {
        CycleDir::Previous => previous_chapter(chap, index, toc),
        CycleDir::Next => next_chapter(chap, index, toc),
    }
}

fn previous_chapter<'a>(
    chap: Option<&TocEntry>,
    index: usize,
    toc: &'a [TocEntry],
) -> Option<&'a TocEntry> {
    for entry in toc.iter().rev() {
        let result = previous_chapter(chap, index, &entry.children);
        if result.is_some() {
            return result;
        }

        if let Some(chap) = chap {
            if entry.index < chap.index {
                if let Location::Exact(entry_index) = entry.location {
                    if entry_index != index {
                        return Some(entry);
                    }
                }
            }
        } else {
            if let Location::Exact(entry_index) = entry.location {
                if entry_index < index {
                    return Some(entry);
                }
            }
        }
    }
    None
}

fn next_chapter<'a>(
    chap: Option<&TocEntry>,
    index: usize,
    toc: &'a [TocEntry],
) -> Option<&'a TocEntry> {
    for entry in toc {
        if let Some(chap) = chap {
            if entry.index > chap.index {
                if let Location::Exact(entry_index) = entry.location {
                    if entry_index != index {
                        return Some(entry);
                    }
                }
            }
        } else {
            if let Location::Exact(entry_index) = entry.location {
                if entry_index > index {
                    return Some(entry);
                }
            }
        }

        let result = next_chapter(chap, index, &entry.children);
        if result.is_some() {
            return result;
        }
    }
    None
}

pub fn chapter_from_uri<'a>(target_uri: &str, toc: &'a [TocEntry]) -> Option<&'a TocEntry> {
    for entry in toc {
        if let Location::Uri(ref uri) = entry.location {
            if uri.starts_with(target_uri) {
                return Some(entry);
            }
        }
        let result = chapter_from_uri(target_uri, &entry.children);
        if result.is_some() {
            return result;
        }
    }
    None
}

const CPUINFO_KEYS: [&str; 3] = ["Processor", "Features", "Hardware"];
const HWINFO_KEYS: [&str; 19] = [
    "CPU",
    "PCB",
    "DisplayPanel",
    "DisplayCtrl",
    "DisplayBusWidth",
    "DisplayResolution",
    "FrontLight",
    "FrontLight_LEDrv",
    "FL_PWM",
    "TouchCtrl",
    "TouchType",
    "Battery",
    "IFlash",
    "RamSize",
    "RamType",
    "LightSensor",
    "HallSensor",
    "RSensor",
    "Wifi",
];

#[cfg(target_os = "linux")]
const PF_KTHREAD: u64 = 0x0020_0000;

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProcStat {
    state: char,
    flags: u64,
}

#[cfg(target_os = "linux")]
impl ProcStat {
    fn parse(line: &str) -> Option<Self> {
        let (_, fields) = line.rsplit_once(')')?;
        let mut fields = fields.split_whitespace();
        let state = fields.next()?.chars().next()?;
        let flags = fields.nth(5)?.parse().ok()?;
        Some(Self { state, flags })
    }

    fn is_kernel_thread_in_d_state(&self) -> bool {
        self.state == 'D' && self.flags & PF_KTHREAD != 0
    }
}

#[cfg(target_os = "linux")]
fn count_kernel_threads_in_d_state() -> usize {
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))
        })
        .filter_map(|entry| fs::read_to_string(entry.path().join("stat")).ok())
        .filter_map(|line| ProcStat::parse(&line))
        .filter(ProcStat::is_kernel_thread_in_d_state)
        .count()
}

#[cfg(target_os = "linux")]
fn load_averages_excluding(load: (f64, f64, f64), excluded: usize) -> (f64, f64, f64) {
    let excluded = excluded as f64;
    (
        (load.0 - excluded).max(0.0),
        (load.1 - excluded).max(0.0),
        (load.2 - excluded).max(0.0),
    )
}

pub fn sys_info_as_html(
    model: crate::device::Model,
    mark: u8,
    network: Option<&crate::device::wifi::NetworkInfo>,
) -> String {
    let mut buf = "<html>\n\t<head>\n\t\t<title>System Info</title>\n\t\t\
                   <link rel=\"stylesheet\" type=\"text/css\" \
                   href=\"css/sysinfo.css\"/>\n\t</head>\n\t<body>\n"
        .to_string();

    buf.push_str("\t\t<table>\n");

    get_version().write_as_html_to(&mut buf);

    buf.push_str("\t\t\t<tr>\n");
    buf.push_str("\t\t\t\t<td class=\"key\">Model name</td>\n");
    buf.push_str(&format!("\t\t\t\t<td class=\"value\">{}</td>\n", model));
    buf.push_str("\t\t\t</tr>\n");

    buf.push_str("\t\t\t<tr>\n");
    buf.push_str("\t\t\t\t<td class=\"key\">Hardware</td>\n");
    buf.push_str(&format!("\t\t\t\t<td class=\"value\">Mark {}</td>\n", mark));
    buf.push_str("\t\t\t</tr>\n");
    buf.push_str("\t\t\t<tr class=\"sep\"></tr>\n");

    for (name, var) in [
        ("Code name", "PRODUCT"),
        ("Model number", "MODEL_NUMBER"),
        ("Firmware version", "FIRMWARE_VERSION"),
    ]
    .iter()
    {
        if let Ok(value) = env::var(var) {
            buf.push_str("\t\t\t<tr>\n");
            buf.push_str(&format!("\t\t\t\t<td class=\"key\">{}</td>\n", name));
            buf.push_str(&format!("\t\t\t\t<td class=\"value\">{}</td>\n", value));
            buf.push_str("\t\t\t</tr>\n");
        }
    }

    buf.push_str("\t\t\t<tr class=\"sep\"></tr>\n");

    if let Some(network) = network {
        buf.push_str("\t\t\t<tr>\n");
        buf.push_str("\t\t\t\t<td>IP Address</td>\n");
        buf.push_str(&format!("\t\t\t\t<td>{}</td>\n", network.ip));
        buf.push_str("\t\t\t</tr>\n");
        buf.push_str("\t\t\t<tr>\n");
        buf.push_str("\t\t\t\t<td>Wi-Fi Network</td>\n");
        buf.push_str(&format!("\t\t\t\t<td>{}</td>\n", network.essid));
        buf.push_str("\t\t\t</tr>\n");
    }

    if let Ok(info) = statvfs::statvfs(INTERNAL_CARD_ROOT) {
        let fbs = info.fragment_size() as u64;
        let free = info.blocks_free() as u64 * fbs;
        let total = info.blocks() as u64 * fbs;
        buf.push_str("\t\t\t<tr>\n");
        buf.push_str("\t\t\t\t<td>Storage (Free / Total)</td>\n");
        buf.push_str(&format!(
            "\t\t\t\t<td>{} / {}</td>\n",
            free.human_size(),
            total.human_size()
        ));
        buf.push_str("\t\t\t</tr>\n");
    }

    #[cfg(target_os = "linux")]
    {
        if let Some((available, total)) = crate::memory::available_and_total_memory() {
            buf.push_str("\t\t\t<tr>\n");
            buf.push_str("\t\t\t\t<td>Memory (Available / Total)</td>\n");
            buf.push_str(&format!(
                "\t\t\t\t<td>{} / {}</td>\n",
                available.human_size(),
                total.human_size()
            ));
            buf.push_str("\t\t\t</tr>\n");
        }

        if let Ok(info) = sysinfo::sysinfo() {
            let load = info.load_average();
            let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
            buf.push_str("\t\t\t<tr>\n");
            buf.push_str("\t\t\t\t<td>Load Average</td>\n");
            buf.push_str(&format!(
                "\t\t\t\t<td>{:.2} {:.2} {:.2} ({} CPUs)</td>\n",
                load.0, load.1, load.2, cpus
            ));
            buf.push_str("\t\t\t</tr>\n");

            let excluded = count_kernel_threads_in_d_state();
            if excluded > 0 {
                let adjusted = load_averages_excluding(load, excluded);
                buf.push_str("\t\t\t<tr>\n");
                buf.push_str(&format!(
                    "\t\t\t\t<td>Load Average (excl. {} kernel threads)</td>\n",
                    excluded
                ));
                buf.push_str(&format!(
                    "\t\t\t\t<td>{:.2} {:.2} {:.2}</td>\n",
                    adjusted.0, adjusted.1, adjusted.2
                ));
                buf.push_str("\t\t\t</tr>\n");
            }
        }
    }

    buf.push_str("\t\t\t<tr class=\"sep\"></tr>\n");

    if let Ok(info) = fs::read_to_string("/proc/cpuinfo") {
        for line in info.lines() {
            if let Some(index) = line.find(':') {
                let key = line[0..index].trim();
                let value = line[index + 1..].trim();
                if CPUINFO_KEYS.contains(&key) {
                    buf.push_str("\t\t\t<tr>\n");
                    buf.push_str(&format!("\t\t\t\t<td class=\"key\">{}</td>\n", key));
                    buf.push_str(&format!("\t\t\t\t<td class=\"value\">{}</td>\n", value));
                    buf.push_str("\t\t\t</tr>\n");
                }
            }
        }
    }

    buf.push_str("\t\t\t<tr class=\"sep\"></tr>\n");

    let output = Command::new("/bin/ntx_hwconfig")
        .args(&["-s", "/dev/mmcblk0"])
        .output()
        .map_err(|e| error!("Can't execute command: {:#}.", e))
        .ok();

    let mut map = FxHashMap::default();

    if let Some(stdout) = output.and_then(|output| String::from_utf8(output.stdout).ok()) {
        let re = Regex::new(r#"\[\d+\]\s+(?P<key>[^=]+)='(?P<value>[^']+)'"#).unwrap();
        for caps in re.captures_iter(&stdout) {
            map.insert(caps["key"].to_string(), caps["value"].to_string());
        }
    }

    if !map.is_empty() {
        for key in HWINFO_KEYS.iter() {
            if let Some(value) = map.get(*key) {
                buf.push_str("\t\t\t<tr>\n");
                buf.push_str(&format!("\t\t\t\t<td>{}</td>\n", key));
                buf.push_str(&format!("\t\t\t\t<td>{}</td>\n", value));
                buf.push_str("\t\t\t</tr>\n");
            }
        }
    }

    buf.push_str("\t\t</table>\n\t</body>\n</html>");
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};
    use std::path::PathBuf;

    #[test]
    fn href_decoded_expands_percent_encoding_only() {
        assert_eq!(Href::from("chap%20one.xhtml").decoded(), "chap one.xhtml");
        assert_eq!(
            Href::from("a&amp;b.xhtml").decoded(),
            "a&amp;b.xhtml",
            "entity-looking names must survive: the parser decoded them already"
        );
    }

    #[test]
    fn test_file_kind_recognizes_htm_extension() {
        let path = PathBuf::from("test_file.htm");
        let kind = file_kind(&path);
        assert_eq!(kind, Some(FileExtension::Html));
    }

    #[test]
    fn test_file_kind_recognizes_html_extension() {
        let path = PathBuf::from("test_file.html");
        let kind = file_kind(&path);
        assert_eq!(kind, Some(FileExtension::Html));
    }

    #[test]
    fn test_file_kind_case_insensitive() {
        let path_upper = PathBuf::from("test_file.HTM");
        let path_mixed = PathBuf::from("test_file.HtM");
        assert_eq!(file_kind(&path_upper), Some(FileExtension::Html));
        assert_eq!(file_kind(&path_mixed), Some(FileExtension::Html));
    }

    #[test]
    fn sys_info_as_html_includes_network_when_provided() {
        let network = crate::device::wifi::NetworkInfo {
            ip: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            essid: crate::device::wifi::Essid::new("Home"),
        };
        let html = sys_info_as_html(crate::device::Model::TestDevice, 7, Some(&network));
        assert!(html.contains("IP Address"));
        assert!(html.contains("10.0.0.2"));
        assert!(html.contains("Wi-Fi Network"));
        assert!(html.contains("Home"));
    }

    #[test]
    fn sys_info_as_html_omits_network_rows_when_none() {
        let html = sys_info_as_html(crate::device::Model::TestDevice, 7, None);
        assert!(!html.contains("IP Address"));
        assert!(!html.contains("Wi-Fi Network"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_stat_parses_comm_with_spaces_and_parens() {
        let line = "1234 (kworker (0:1) h) D 2 0 0 0 -1 2129984 0 0";
        assert_eq!(
            ProcStat::parse(line),
            Some(ProcStat {
                state: 'D',
                flags: 2129984,
            })
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_stat_matches_only_kernel_threads_in_d_state() {
        let kthread_d = "2 (kthreadd) D 0 0 0 0 -1 2129984 0 0";
        let userspace_d = "100 (app) D 1 2 3 4 5 4194560 0 0";
        let kthread_s = "3 (kworker) S 2 0 0 0 -1 2129984 0 0";
        assert!(
            ProcStat::parse(kthread_d)
                .unwrap()
                .is_kernel_thread_in_d_state()
        );
        assert!(
            !ProcStat::parse(userspace_d)
                .unwrap()
                .is_kernel_thread_in_d_state()
        );
        assert!(
            !ProcStat::parse(kthread_s)
                .unwrap()
                .is_kernel_thread_in_d_state()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn load_averages_excluding_floors_at_zero() {
        assert_eq!(load_averages_excluding((5.0, 4.5, 1.0), 2), (3.0, 2.5, 0.0));
        assert_eq!(
            load_averages_excluding((0.25, 0.5, 0.75), 1),
            (0.0, 0.0, 0.0)
        );
    }
}
