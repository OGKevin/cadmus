use super::html::css::CssParser;
use super::html::dom::NodeRef;
use super::html::engine::{Engine, Page, ResourceFetcher};
use super::html::layout::TextAlign;
use super::html::layout::{DrawCommand, DrawState, ImageCommand, RootData, TextCommand};
use super::html::layout::{LoopContext, StyleData};
use super::html::style::StyleSheet;
use super::html::xml::parse_xml;
use super::pdf::PdfOpener;
use crate::document::{
    BoundedText, Document, Href, Location, TextLocation, TocEntry, chapter_from_uri,
};
use crate::framebuffer::Pixmap;
use crate::geom::{Boundary, CycleDir};
use crate::helpers::Normalize;
use crate::unit::pt_to_px;
use anyhow::{Error, format_err};
use opf::{ManifestEntry, OpfDocument, opf_path_from_container, parse_toc};
use percent_encoding::percent_decode_str;
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

mod opf;

const VIEWER_STYLESHEET: &str = "css/epub.css";
const USER_STYLESHEET: &str = "css/epub-user.css";

type UriCache = FxHashMap<String, usize>;

/// Which table-of-contents document `toc_from_href` should parse.
#[derive(Debug)]
enum TocDocumentKind {
    /// EPUB 2 NCX, selected from the spine `toc` item rather than the filename.
    Ncx,
    /// EPUB 3 navigation document, selected from the manifest `nav` property.
    Nav,
}

fn toc_entries_have_title(entries: &[TocEntry]) -> bool {
    entries
        .iter()
        .any(|entry| !entry.title.trim().is_empty() || toc_entries_have_title(&entry.children))
}

impl<R: Read + Seek> ResourceFetcher for ZipArchive<R> {
    fn fetch(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        let mut file = self.by_name(name)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }
}

/// Generic EPUB document that works with any Read + Seek source.
pub struct EpubDocument<R: Read + Seek> {
    archive: ZipArchive<R>,
    info: OpfDocument,
    parent: PathBuf,
    engine: Engine,
    spine: Vec<Chunk>,
    cache: FxHashMap<usize, Vec<Page>>,
    ignore_document_css: bool,
}

/// Type alias for file-based EPUB documents (backward compatibility).
pub type EpubDocumentFile = EpubDocument<File>;

/// Type alias for static EPUB documents (zero-copy for embedded assets).
pub type EpubDocumentStatic = EpubDocument<Cursor<&'static [u8]>>;

#[derive(Debug)]
struct Chunk {
    path: String,
    size: usize,
}

unsafe impl<R: Read + Seek> Send for EpubDocument<R> {}
unsafe impl<R: Read + Seek> Sync for EpubDocument<R> {}

/// Resolves spine `idref` values to [`Chunk`]s by probing the zip archive.
///
/// For each `idref` the function:
/// 1. Looks up the matching [`ManifestEntry`] to get the file's `href`.
/// 2. Percent-decodes the `href` and resolves it relative to `opf_parent` to
///    obtain the archive-relative path. The OPF parser already decoded XML
///    character references in the attribute value; decoding them again would
///    turn a literal `&amp;` in a file name into `&`.
/// 3. Opens the entry in the archive to read its **uncompressed byte size**.
///    The size is stored on [`Chunk`] and used as the chapter's contribution
///    to the global byte-offset coordinate system (reading positions, bookmarks).
///
/// Entries with no matching manifest item or with a non-UTF-8 path are silently
/// skipped — those indicate a structurally malformed EPUB. Entries whose file
/// is missing from the archive are logged at error level and skipped.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip_all,
        fields(
            manifest_entries = manifest.len(),
            idrefs = idrefs.len(),
            opf_parent = %opf_parent.display()
        )
    )
)]
fn build_spine<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    manifest: &[ManifestEntry],
    idrefs: &[String],
    opf_parent: &Path,
) -> Vec<Chunk> {
    idrefs
        .iter()
        .filter_map(|idref| {
            let entry = manifest.iter().find(|e| e.id == *idref)?;
            let href = percent_decode_str(&entry.href).decode_utf8_lossy();
            let path = opf_parent.join::<&str>(href.as_ref()).normalize();
            let path = path.to_str()?.to_string();

            let result = archive.by_name(&path).map(|zf| Chunk {
                path: path.clone(),
                size: zf.size() as usize,
            });

            match result {
                Ok(chunk) => Some(chunk),
                Err(e) => {
                    tracing::error!(
                        path,
                        error = %e,
                        "spine entry missing from archive"
                    );
                    None
                }
            }
        })
        .collect()
}

impl<R: Read + Seek> EpubDocument<R> {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn from_archive(mut archive: ZipArchive<R>, install_dir: &Path) -> Result<Self, Error> {
        let opf_path = {
            let mut zf = archive.by_name("META-INF/container.xml")?;
            let mut text = String::new();
            zf.read_to_string(&mut text)?;
            opf_path_from_container(&text)
        }
        .ok_or_else(|| format_err!("can't get the OPF path"))?;

        let parent = Path::new(&opf_path)
            .parent()
            .unwrap_or_else(|| Path::new(""));

        let opf_text = {
            let mut zf = archive.by_name(&opf_path)?;
            let mut text = String::new();
            zf.read_to_string(&mut text)?;
            text
        };

        let info = OpfDocument::parse(opf_text)
            .ok_or_else(|| format_err!("failed to parse OPF document"))?;

        let (idrefs, _) = info.spine_idrefs();
        let spine = build_spine(&mut archive, info.manifest(), idrefs, parent);

        if spine.is_empty() {
            return Err(format_err!("the spine is empty"));
        }

        Ok(EpubDocument {
            archive,
            info,
            parent: parent.to_path_buf(),
            engine: Engine::new(install_dir),
            spine,
            cache: FxHashMap::default(),
            ignore_document_css: false,
        })
    }

    fn offset(&self, index: usize) -> usize {
        self.spine.iter().take(index).map(|c| c.size).sum()
    }

    fn size(&self) -> usize {
        self.offset(self.spine.len())
    }

    fn vertebra_coordinates_with<F>(&self, test: F) -> Option<(usize, usize)>
    where
        F: Fn(usize, usize) -> bool,
    {
        let mut start_offset = 0;
        let mut end_offset = start_offset;
        let mut index = 0;

        while index < self.spine.len() {
            end_offset += self.spine[index].size;
            if test(index, end_offset) {
                return Some((index, start_offset));
            }
            start_offset = end_offset;
            index += 1;
        }

        None
    }

    fn vertebra_coordinates(&self, offset: usize) -> Option<(usize, usize)> {
        self.vertebra_coordinates_with(|_, end_offset| offset < end_offset)
    }

    fn vertebra_coordinates_from_name(&self, name: &str) -> Option<(usize, usize)> {
        self.vertebra_coordinates_with(|index, _| self.spine[index].path == name)
    }

    #[inline]
    fn page_index(&mut self, offset: usize, index: usize, start_offset: usize) -> Option<usize> {
        if !self.cache.contains_key(&index) {
            let display_list = self.build_display_list(index, start_offset);
            self.cache.insert(index, display_list);
        }
        self.cache.get(&index).map(|display_list| {
            if display_list.len() < 2
                || display_list[1].first().map(|dc| offset < dc.offset()) == Some(true)
            {
                return 0;
            } else if display_list[display_list.len() - 1]
                .first()
                .map(|dc| offset >= dc.offset())
                == Some(true)
            {
                return display_list.len() - 1;
            } else {
                for i in 1..display_list.len() - 1 {
                    if display_list[i].first().map(|dc| offset >= dc.offset()) == Some(true)
                        && display_list[i + 1].first().map(|dc| offset < dc.offset()) == Some(true)
                    {
                        return i;
                    }
                }
            }
            0
        })
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, cache), fields(uri))
    )]
    fn resolve_link(&mut self, uri: &str, cache: &mut UriCache) -> Option<usize> {
        let frag_index_opt = uri.find('#');
        let name = &uri[..frag_index_opt.unwrap_or_else(|| uri.len())];

        let (index, start_offset) = self.vertebra_coordinates_from_name(name)?;

        if frag_index_opt.is_some() {
            let mut text = String::new();
            {
                let mut zf = self.archive.by_name(name).ok()?;
                zf.read_to_string(&mut text).ok()?;
            }
            let root = parse_xml(&text);
            self.cache_uris(root.root(), name, start_offset, cache);
            cache.get(uri).cloned()
        } else {
            let page_index = self.page_index(start_offset, index, start_offset)?;
            let offset = self
                .cache
                .get(&index)
                .and_then(|display_list| display_list[page_index].first())
                .map(DrawCommand::offset)?;
            cache.insert(uri.to_string(), offset);
            Some(offset)
        }
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, node, cache), fields(name, start_offset))
    )]
    fn cache_uris(&mut self, node: NodeRef, name: &str, start_offset: usize, cache: &mut UriCache) {
        if let Some(id) = node.attribute("id") {
            let location = start_offset + node.offset();
            cache.insert(format!("{}#{}", name, id), location);
        }
        for child in node.children() {
            self.cache_uris(child, name, start_offset, cache);
        }
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(index, start_offset))
    )]
    fn build_display_list(&mut self, index: usize, start_offset: usize) -> Vec<Page> {
        let mut text = String::new();
        let mut spine_dir = PathBuf::default();

        {
            let path = &self.spine[index].path;
            if let Some(parent) = Path::new(path).parent() {
                spine_dir = parent.to_path_buf();
            }

            if let Ok(mut zf) = self.archive.by_name(path) {
                zf.read_to_string(&mut text).ok();
            }
        }

        let mut root = parse_xml(&text);
        root.wrap_lost_inlines();

        let mut stylesheet = StyleSheet::new();

        if let Ok(text) = fs::read_to_string(VIEWER_STYLESHEET) {
            let mut css = CssParser::new(&text).parse();
            stylesheet.append(&mut css, true);
        }

        if let Ok(text) = fs::read_to_string(USER_STYLESHEET) {
            let mut css = CssParser::new(&text).parse();
            stylesheet.append(&mut css, true);
        }

        if !self.ignore_document_css {
            let mut inner_css = StyleSheet::new();
            if let Some(head) = root.root().find("head") {
                for child in head.children() {
                    if child.tag_name() == Some("link")
                        && child.attribute("rel") == Some("stylesheet")
                    {
                        if let Some(href) = child.attribute("href") {
                            if let Some(name) = spine_dir.join(href).normalize().to_str() {
                                let mut text = String::new();
                                if let Ok(mut zf) = self.archive.by_name(name) {
                                    zf.read_to_string(&mut text).ok();
                                    let mut css = CssParser::new(&text).parse();
                                    inner_css.append(&mut css, false);
                                }
                            }
                        }
                    } else if child.tag_name() == Some("style")
                        && child.attribute("type") == Some("text/css")
                    {
                        let mut css = CssParser::new(&child.text()).parse();
                        inner_css.append(&mut css, false);
                    }
                }
            }

            stylesheet.append(&mut inner_css, true);
        }

        let mut display_list = Vec::new();

        if let Some(body) = root.root().find("body") {
            let mut rect = self.engine.rect();
            rect.shrink(&self.engine.margin);

            let language = self.language().or_else(|| {
                root.root()
                    .find("html")
                    .and_then(|html| html.attribute("xml:lang"))
                    .map(String::from)
            });

            let style = StyleData {
                language,
                font_size: self.engine.font_size,
                line_height: pt_to_px(
                    self.engine.line_height * self.engine.font_size,
                    self.engine.dpi,
                )
                .round() as i32,
                text_align: self.engine.text_align,
                start_x: rect.min.x,
                end_x: rect.max.x,
                width: rect.max.x - rect.min.x,
                ..Default::default()
            };

            let loop_context = LoopContext::default();
            let mut draw_state = DrawState {
                position: rect.min,
                ..Default::default()
            };

            let root_data = RootData {
                start_offset,
                spine_dir,
                rect,
            };

            display_list.push(Vec::new());

            self.engine.build_display_list(
                body,
                &style,
                &loop_context,
                &stylesheet,
                &root_data,
                &mut self.archive,
                &mut draw_state,
                &mut display_list,
            );

            display_list.retain(|page| !page.is_empty());

            if display_list.is_empty() {
                display_list.push(vec![DrawCommand::Marker(start_offset + body.offset())]);
            }
        } else {
            display_list.push(vec![DrawCommand::Marker(start_offset)]);
        }

        display_list
    }

    pub fn categories(&self) -> BTreeSet<String> {
        self.info.categories()
    }

    fn chapter_aux<'a>(
        &mut self,
        toc: &'a [TocEntry],
        offset: usize,
        next_offset: usize,
        path: &str,
        end_offset: &mut usize,
        chap_before: &mut Option<&'a TocEntry>,
        offset_before: &mut usize,
        chap_after: &mut Option<&'a TocEntry>,
        offset_after: &mut usize,
    ) {
        for entry in toc {
            if let Location::Uri(ref uri) = entry.location {
                if uri.starts_with(path) {
                    if let Some(entry_offset) = self.resolve_location(entry.location.clone()) {
                        if entry_offset < offset
                            && (chap_before.is_none() || entry_offset > *offset_before)
                        {
                            *chap_before = Some(entry);
                            *offset_before = entry_offset;
                        }
                        if entry_offset >= offset
                            && entry_offset < next_offset
                            && (chap_after.is_none() || entry_offset < *offset_after)
                        {
                            *chap_after = Some(entry);
                            *offset_after = entry_offset;
                        }
                        if entry_offset >= next_offset && entry_offset < *end_offset {
                            *end_offset = entry_offset;
                        }
                    }
                }
            }
            self.chapter_aux(
                &entry.children,
                offset,
                next_offset,
                path,
                end_offset,
                chap_before,
                offset_before,
                chap_after,
                offset_after,
            );
        }
    }

    fn previous_chapter<'a>(
        &mut self,
        chap: Option<&TocEntry>,
        start_offset: usize,
        end_offset: usize,
        toc: &'a [TocEntry],
    ) -> Option<&'a TocEntry> {
        for entry in toc.iter().rev() {
            let result = self.previous_chapter(chap, start_offset, end_offset, &entry.children);
            if result.is_some() {
                return result;
            }

            if let Some(chap) = chap {
                if entry.index < chap.index {
                    let entry_offset = self.resolve_location(entry.location.clone())?;
                    if entry_offset < start_offset || entry_offset >= end_offset {
                        return Some(entry);
                    }
                }
            } else {
                let entry_offset = self.resolve_location(entry.location.clone())?;
                if entry_offset < start_offset {
                    return Some(entry);
                }
            }
        }
        None
    }

    fn next_chapter<'a>(
        &mut self,
        chap: Option<&TocEntry>,
        start_offset: usize,
        end_offset: usize,
        toc: &'a [TocEntry],
    ) -> Option<&'a TocEntry> {
        for entry in toc {
            if let Some(chap) = chap {
                if entry.index > chap.index {
                    let entry_offset = self.resolve_location(entry.location.clone())?;
                    if entry_offset < start_offset || entry_offset >= end_offset {
                        return Some(entry);
                    }
                }
            } else {
                let entry_offset = self.resolve_location(entry.location.clone())?;
                if entry_offset >= end_offset {
                    return Some(entry);
                }
            }

            let result = self.next_chapter(chap, start_offset, end_offset, &entry.children);
            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub fn series(&self) -> Option<(String, String)> {
        self.info.series()
    }

    pub fn cover_image(&self) -> Option<String> {
        self.info.cover_image_href()
    }

    pub fn description(&self) -> Option<String> {
        self.metadata("dc:description")
    }

    pub fn publisher(&self) -> Option<String> {
        self.metadata("dc:publisher")
    }

    pub fn language(&self) -> Option<String> {
        self.metadata("dc:language")
    }

    pub fn year(&self) -> Option<String> {
        self.metadata("dc:date")
            .map(|s| s.chars().take(4).collect())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    fn nav_document_href(&self) -> Option<Href> {
        self.info
            .manifest()
            .iter()
            .find(|e| e.properties.split_whitespace().any(|p| p == "nav"))
            .map(|e| Href::from(e.href.as_str()))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    fn ncx_href(&self) -> Option<Href> {
        let toc_id = self.info.spine_toc_id()?;
        self.info
            .manifest()
            .iter()
            .find(|e| e.id == toc_id)
            .map(|e| Href::from(e.href.as_str()))
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(href = href.as_str(), kind = ?kind))
    )]
    fn toc_from_href(&mut self, href: &Href, kind: TocDocumentKind) -> Option<Vec<TocEntry>> {
        let archive_path = self
            .parent
            .join(href.decoded())
            .normalize()
            .to_string_lossy()
            .into_owned();
        if Path::new(&archive_path).parent().is_none() {
            tracing::error!(
                path = %archive_path,
                "TOC path has no parent directory"
            );
            return None;
        }

        let mut text = String::new();
        {
            let mut zf = self.archive.by_name(&archive_path).ok()?;
            zf.read_to_string(&mut text).ok()?;
        }

        let is_ncx = matches!(kind, TocDocumentKind::Ncx);
        let Some(toc) = parse_toc(&text, &archive_path, is_ncx) else {
            match kind {
                TocDocumentKind::Ncx => {
                    tracing::error!(href = href.as_str(), "NCX has no navMap");
                }
                TocDocumentKind::Nav => {
                    tracing::error!(href = href.as_str(), "nav document has no toc nav");
                }
            }
            return None;
        };
        let entries = toc.into_entries();
        if matches!(kind, TocDocumentKind::Nav) && !toc_entries_have_title(&entries) {
            tracing::error!(href = href.as_str(), "nav toc has no titles");
            return None;
        }
        Some(entries)
    }
}

impl EpubDocumentFile {
    pub fn new<P: AsRef<Path>>(path: P, install_dir: &Path) -> Result<Self, Error> {
        let file = File::open(path)?;
        let archive = ZipArchive::new(file)?;
        Self::from_archive(archive, install_dir)
    }
}

impl EpubDocumentStatic {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn new_from_static(bytes: &'static [u8], install_dir: &Path) -> Result<Self, Error> {
        let cursor = Cursor::new(bytes);
        let archive = ZipArchive::new(cursor)?;
        Self::from_archive(archive, install_dir)
    }
}

impl<R: Read + Seek> Document for EpubDocument<R> {
    fn preview_pixmap(&mut self, width: f32, height: f32, samples: usize) -> Option<Pixmap> {
        let opener = PdfOpener::new()?;
        self.cover_image()
            .map(|path| self.parent.join(path).to_string_lossy().into_owned())
            .and_then(|path| {
                self.archive
                    .fetch(&path)
                    .ok()
                    .and_then(|buf| opener.open_memory(&path, &buf))
                    .and_then(|mut doc| {
                        doc.dims(0).and_then(|dims| {
                            let scale = (width / dims.0).min(height / dims.1);
                            doc.pixmap(Location::Exact(0), scale, samples)
                        })
                    })
            })
            .or_else(|| {
                self.dims(0).and_then(|dims| {
                    let scale = (width / dims.0).min(height / dims.1);
                    self.pixmap(Location::Exact(0), scale, samples)
                })
            })
            .map(|(pixmap, _)| pixmap)
    }

    #[inline]
    fn dims(&self, _index: usize) -> Option<(f32, f32)> {
        Some((self.engine.dims.0 as f32, self.engine.dims.1 as f32))
    }

    fn pages_count(&self) -> usize {
        self.spine.iter().map(|c| c.size).sum()
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    fn toc(&mut self) -> Option<Vec<TocEntry>> {
        if let Some(href) = self.nav_document_href()
            && let Some(entries) = self.toc_from_href(&href, TocDocumentKind::Nav)
        {
            return Some(entries);
        }
        let href = self.ncx_href()?;
        self.toc_from_href(&href, TocDocumentKind::Ncx)
    }

    fn chapter<'a>(&mut self, offset: usize, toc: &'a [TocEntry]) -> Option<(&'a TocEntry, f32)> {
        let next_offset = self
            .resolve_location(Location::Next(offset))
            .unwrap_or(usize::MAX);
        let (index, start_offset) = self.vertebra_coordinates(offset)?;
        let path = self.spine[index].path.clone();
        let mut end_offset = start_offset + self.spine[index].size;
        let mut chap_before = None;
        let mut chap_after = None;
        let mut offset_before = 0;
        let mut offset_after = usize::MAX;

        self.chapter_aux(
            toc,
            offset,
            next_offset,
            &path,
            &mut end_offset,
            &mut chap_before,
            &mut offset_before,
            &mut chap_after,
            &mut offset_after,
        );

        if chap_after.is_none() && chap_before.is_none() {
            for i in (0..index).rev() {
                let chap = chapter_from_uri(&self.spine[i].path, toc);
                if chap.is_some() {
                    end_offset = if let Some(j) = (index + 1..self.spine.len())
                        .find(|&j| chapter_from_uri(&self.spine[j].path, toc).is_some())
                    {
                        self.offset(j)
                    } else {
                        self.size()
                    };
                    let chap_offset = self.offset(i);
                    let progress =
                        (offset - chap_offset) as f32 / (end_offset - chap_offset) as f32;
                    return chap.zip(Some(progress));
                }
            }
            None
        } else {
            match (chap_after, chap_before) {
                (Some(..), _) => chap_after.zip(Some(0.0)),
                (None, Some(..)) => chap_before.zip(Some(
                    (offset - offset_before) as f32 / (end_offset - offset_before) as f32,
                )),
                _ => None,
            }
        }
    }

    fn chapter_relative<'a>(
        &mut self,
        offset: usize,
        dir: CycleDir,
        toc: &'a [TocEntry],
    ) -> Option<&'a TocEntry> {
        let next_offset = self
            .resolve_location(Location::Next(offset))
            .unwrap_or(usize::MAX);
        let chap = self.chapter(offset, toc).map(|(c, _)| c);

        match dir {
            CycleDir::Previous => self.previous_chapter(chap, offset, next_offset, toc),
            CycleDir::Next => self.next_chapter(chap, offset, next_offset, toc),
        }
    }

    fn resolve_location(&mut self, loc: Location) -> Option<usize> {
        self.engine.load_fonts();

        match loc {
            Location::Exact(offset) => {
                let (index, start_offset) = self.vertebra_coordinates(offset)?;
                let page_index = self.page_index(offset, index, start_offset)?;
                self.cache
                    .get(&index)
                    .and_then(|display_list| display_list[page_index].first())
                    .map(DrawCommand::offset)
            }
            Location::Previous(offset) => {
                let (index, start_offset) = self.vertebra_coordinates(offset)?;
                let page_index = self.page_index(offset, index, start_offset)?;
                if page_index > 0 {
                    self.cache.get(&index).and_then(|display_list| {
                        display_list[page_index - 1]
                            .first()
                            .map(DrawCommand::offset)
                    })
                } else {
                    if index == 0 {
                        return None;
                    }
                    let (index, start_offset) =
                        (index - 1, start_offset - self.spine[index - 1].size);
                    if !self.cache.contains_key(&index) {
                        let display_list = self.build_display_list(index, start_offset);
                        self.cache.insert(index, display_list);
                    }
                    self.cache.get(&index).and_then(|display_list| {
                        display_list
                            .last()
                            .and_then(|page| page.first())
                            .map(DrawCommand::offset)
                    })
                }
            }
            Location::Next(offset) => {
                let (index, start_offset) = self.vertebra_coordinates(offset)?;
                let page_index = self.page_index(offset, index, start_offset)?;
                if page_index < self.cache.get(&index).map(Vec::len)? - 1 {
                    self.cache.get(&index).and_then(|display_list| {
                        display_list[page_index + 1]
                            .first()
                            .map(DrawCommand::offset)
                    })
                } else {
                    if index == self.spine.len() - 1 {
                        return None;
                    }
                    let (index, start_offset) = (index + 1, start_offset + self.spine[index].size);
                    if !self.cache.contains_key(&index) {
                        let display_list = self.build_display_list(index, start_offset);
                        self.cache.insert(index, display_list);
                    }
                    self.cache.get(&index).and_then(|display_list| {
                        display_list
                            .first()
                            .and_then(|page| page.first())
                            .map(|dc| dc.offset())
                    })
                }
            }
            Location::LocalUri(offset, ref uri) => {
                let mut cache = FxHashMap::default();
                let normalized_uri: String = {
                    let (index, _) = self.vertebra_coordinates(offset)?;
                    let path = &self.spine[index].path;
                    if uri.starts_with('#') {
                        format!("{}{}", path, uri)
                    } else {
                        let parent = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
                        parent.join(uri).normalize().to_string_lossy().into_owned()
                    }
                };
                self.resolve_link(&normalized_uri, &mut cache)
            }
            Location::Uri(ref uri) => {
                let mut cache = FxHashMap::default();
                self.resolve_link(uri, &mut cache)
            }
        }
    }

    fn words(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        if self.spine.is_empty() {
            return None;
        }

        let offset = self.resolve_location(loc)?;
        let (index, start_offset) = self.vertebra_coordinates(offset)?;
        let page_index = self.page_index(offset, index, start_offset)?;

        self.cache.get(&index).map(|display_list| {
            (
                display_list[page_index]
                    .iter()
                    .filter_map(|dc| match dc {
                        DrawCommand::Text(TextCommand {
                            text, rect, offset, ..
                        }) => Some(BoundedText {
                            text: text.clone(),
                            rect: (*rect).into(),
                            location: TextLocation::Dynamic(*offset),
                        }),
                        _ => None,
                    })
                    .collect(),
                offset,
            )
        })
    }

    fn lines(&mut self, _loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        None
    }

    fn links(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        if self.spine.is_empty() {
            return None;
        }

        let offset = self.resolve_location(loc)?;
        let (index, start_offset) = self.vertebra_coordinates(offset)?;
        let page_index = self.page_index(offset, index, start_offset)?;

        self.cache.get(&index).map(|display_list| {
            (
                display_list[page_index]
                    .iter()
                    .filter_map(|dc| match dc {
                        DrawCommand::Text(TextCommand {
                            uri, rect, offset, ..
                        })
                        | DrawCommand::Image(ImageCommand {
                            uri, rect, offset, ..
                        }) if uri.is_some() => Some(BoundedText {
                            text: uri.clone().unwrap(),
                            rect: (*rect).into(),
                            location: TextLocation::Dynamic(*offset),
                        }),
                        _ => None,
                    })
                    .collect(),
                offset,
            )
        })
    }

    fn images(&mut self, loc: Location) -> Option<(Vec<Boundary>, usize)> {
        if self.spine.is_empty() {
            return None;
        }

        let offset = self.resolve_location(loc)?;
        let (index, start_offset) = self.vertebra_coordinates(offset)?;
        let page_index = self.page_index(offset, index, start_offset)?;

        self.cache.get(&index).map(|display_list| {
            (
                display_list[page_index]
                    .iter()
                    .filter_map(|dc| match dc {
                        DrawCommand::Image(ImageCommand { rect, .. }) => Some((*rect).into()),
                        _ => None,
                    })
                    .collect(),
                offset,
            )
        })
    }

    fn pixmap(&mut self, loc: Location, scale: f32, samples: usize) -> Option<(Pixmap, usize)> {
        if self.spine.is_empty() {
            return None;
        }

        let offset = self.resolve_location(loc)?;
        let (index, start_offset) = self.vertebra_coordinates(offset)?;

        let page_index = self.page_index(offset, index, start_offset)?;
        let page = self.cache.get(&index)?.get(page_index)?.clone();

        let pixmap = self
            .engine
            .render_page(&page, scale, samples, &mut self.archive)?;

        Some((pixmap, offset))
    }

    fn layout(&mut self, width: u32, height: u32, font_size: f32, dpi: u16) {
        self.engine.layout(width, height, font_size, dpi);
        self.cache.clear();
    }

    fn set_text_align(&mut self, text_align: TextAlign) {
        self.engine.set_text_align(text_align);
        self.cache.clear();
    }

    fn set_font_family(&mut self, family_name: &str, search_path: &str) {
        self.engine.set_font_family(family_name, search_path);
        self.cache.clear();
    }

    fn set_margin_width(&mut self, width: i32) {
        self.engine.set_margin_width(width);
        self.cache.clear();
    }

    fn set_line_height(&mut self, line_height: f32) {
        self.engine.set_line_height(line_height);
        self.cache.clear();
    }

    fn set_hyphen_penalty(&mut self, hyphen_penalty: i32) {
        self.engine.set_hyphen_penalty(hyphen_penalty);
        self.cache.clear();
    }

    fn set_stretch_tolerance(&mut self, stretch_tolerance: f32) {
        self.engine.set_stretch_tolerance(stretch_tolerance);
        self.cache.clear();
    }

    fn set_ignore_document_css(&mut self, ignore: bool) {
        self.ignore_document_css = ignore;
        self.cache.clear();
    }

    fn title(&self) -> Option<String> {
        self.metadata("dc:title")
    }

    fn author(&self) -> Option<String> {
        // TODO: Consider the opf:file-as attribute?
        self.metadata("dc:creator")
    }

    fn metadata(&self, key: &str) -> Option<String> {
        self.info.metadata_value(key)
    }

    fn is_reflowable(&self) -> bool {
        true
    }

    fn has_synthetic_page_numbers(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::html::dom::XmlTree;
    use crate::document::html::layout::DrawCommand;
    use crate::document::html::xml::XmlParser;
    use opf::OpfDocument;
    use std::io::Write;
    use std::path::PathBuf;
    use zip::write::SimpleFileOptions;

    /// Minimal EPUB chapter that resembles a real spine file: XML declaration,
    /// DOCTYPE, explicit html/head/body, paragraphs with `id` attributes
    /// (needed for `cache_uris` and `DrawCommand::Marker`), and a text span.
    const CHAPTER_HTML: &str = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"\">\n",
        "<html xmlns=\"http://www.w3.org/1999/xhtml\">",
        "<head><title>Test</title></head>",
        "<body>",
        "<p id=\"s1\">First paragraph.</p>",
        "<p id=\"s2\">Second <em>emphasis</em> paragraph.</p>",
        "<p id=\"s3\">Third paragraph with <span>inline</span> content.</p>",
        "</body></html>",
    );

    /// Variant of `CHAPTER_HTML` containing only block-level structure with no
    /// inline text nodes.  Used by the display-list Marker test because the
    /// engine's inline-text layout path requires loaded fonts, whereas the
    /// block path that emits `DrawCommand::Marker` does not.
    const CHAPTER_HTML_BLOCK_ONLY: &str = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"\">\n",
        "<html xmlns=\"http://www.w3.org/1999/xhtml\">",
        "<head></head>",
        "<body>",
        "<div id=\"s1\"><div id=\"s1a\"><div id=\"s1b\"></div></div></div>",
        "<div id=\"s2\"><div id=\"s2a\"></div></div>",
        "<div id=\"s3\"></div>",
        "</body></html>",
    );

    /// Collect `(tag_name, id_attr_value, byte_offset)` for every element that
    /// has an `id` attribute, in document order.
    fn collect_id_offsets(tree: &XmlTree) -> Vec<(String, String, usize)> {
        tree.root()
            .descendants()
            .filter_map(|n| {
                let tag = n.tag_name()?;
                let id = n.attribute("id")?;
                Some((tag.to_string(), id.to_string(), n.offset()))
            })
            .collect()
    }

    /// Collect all `DrawCommand::Marker` offsets from a flat display list, in
    /// order.  Marker offsets are exactly what gets stored as reading positions
    /// and bookmark targets.
    fn collect_marker_offsets(pages: &[Page]) -> Vec<usize> {
        pages
            .iter()
            .flatten()
            .filter_map(|cmd| match cmd {
                DrawCommand::Marker(offset) => Some(*offset),
                _ => None,
            })
            .collect()
    }

    /// Build an in-memory EPUB zip containing a single spine chapter and
    /// return it as a `Vec<u8>` suitable for `EpubDocument::from_archive`.
    fn build_minimal_epub(chapter_html: &str) -> Vec<u8> {
        let buf = Vec::new();
        let cursor = std::io::Cursor::new(buf);
        let mut zip = zip::ZipWriter::new(cursor);
        let opts = SimpleFileOptions::default();

        zip.start_file("META-INF/container.xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
        )
        .unwrap();

        let chapter_bytes = chapter_html.as_bytes();
        zip.start_file("OEBPS/chapter.xhtml", opts).unwrap();
        zip.write_all(chapter_bytes).unwrap();

        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata/>
  <manifest>
    <item id="ch1" href="chapter.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#;
        zip.start_file("OEBPS/content.opf", opts).unwrap();
        zip.write_all(opf.as_bytes()).unwrap();

        zip.finish().unwrap().into_inner()
    }

    /// Verify that `parse_xml` and `XmlParser` assign identical byte offsets
    /// to every element that carries an `id` attribute in a realistic EPUB
    /// chapter.  These offsets are what gets stored as reading positions,
    /// bookmark targets, and annotation anchors.
    #[test]
    fn epub_spine_chapter_id_offsets_match_between_parsers() {
        let xml_offsets = {
            let mut tree = XmlParser::new(CHAPTER_HTML).parse();
            tree.wrap_lost_inlines();
            collect_id_offsets(&tree)
        };

        let h5_offsets = {
            let mut tree = parse_xml(CHAPTER_HTML);
            tree.wrap_lost_inlines();
            collect_id_offsets(&tree)
        };

        assert!(
            !xml_offsets.is_empty(),
            "no id-bearing elements parsed from the test chapter"
        );
        assert_eq!(
            xml_offsets, h5_offsets,
            "id-attribute node offsets differ between XmlParser and parse_xml\n\
             XmlParser: {xml_offsets:?}\n\
             xml5ever: {h5_offsets:?}"
        );
    }

    /// Verify that `cache_uris` (the `#anchor-id` → byte-offset map used for
    /// in-book link resolution) produces identical mappings from both parsers.
    #[test]
    fn epub_spine_chapter_cache_uris_match_between_parsers() {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        let name = "OEBPS/chapter.xhtml";
        let start_offset: usize = 0;

        let xml_cache = {
            let mut cache = UriCache::default();
            let tree = XmlParser::new(CHAPTER_HTML).parse();
            let expected: UriCache = collect_id_offsets(&tree)
                .into_iter()
                .map(|(_, id, offset)| (format!("{name}#{id}"), start_offset + offset))
                .collect();
            assert!(
                !expected.is_empty(),
                "test chapter has no id attributes to map"
            );
            let mut dummy_doc: EpubDocument<std::io::Cursor<Vec<u8>>> = EpubDocument {
                archive: ZipArchive::new(std::io::Cursor::new(build_minimal_epub(CHAPTER_HTML)))
                    .unwrap(),
                info: OpfDocument::empty(),
                parent: PathBuf::default(),
                engine: Engine::new(&root_dir),
                spine: vec![Chunk {
                    path: name.to_string(),
                    size: CHAPTER_HTML.len(),
                }],
                cache: FxHashMap::default(),
                ignore_document_css: false,
            };
            dummy_doc.cache_uris(tree.root(), name, start_offset, &mut cache);
            assert_eq!(
                cache, expected,
                "cache_uris must map every id to its byte offset"
            );
            cache
        };

        let h5_cache = {
            let mut cache = UriCache::default();
            let tree = parse_xml(CHAPTER_HTML);
            let mut dummy_doc: EpubDocument<std::io::Cursor<Vec<u8>>> = EpubDocument {
                archive: ZipArchive::new(std::io::Cursor::new(build_minimal_epub(CHAPTER_HTML)))
                    .unwrap(),
                info: OpfDocument::empty(),
                parent: PathBuf::default(),
                engine: Engine::new(&root_dir),
                spine: vec![Chunk {
                    path: name.to_string(),
                    size: CHAPTER_HTML.len(),
                }],
                cache: FxHashMap::default(),
                ignore_document_css: false,
            };
            dummy_doc.cache_uris(tree.root(), name, start_offset, &mut cache);
            cache
        };

        assert_eq!(
            xml_cache, h5_cache,
            "cache_uris maps differ between XmlParser and parse_xml\n\
             XmlParser: {xml_cache:?}\n\
             xml5ever: {h5_cache:?}"
        );
    }

    /// Verify that `build_display_list` emits `DrawCommand::Marker` commands
    /// with identical offsets whether the spine chapter was parsed by
    /// `XmlParser` or `parse_xml`.  Marker offsets are stored as reading
    /// positions and bookmark byte offsets, so they must be parser-independent.
    ///
    /// Uses a block-only chapter variant (no inline text nodes) so the engine
    /// does not require loaded fonts — the Marker path is font-free.
    #[test]
    fn epub_spine_chapter_marker_offsets_match_between_parsers() {
        let start_offset: usize = 512;

        let xml_markers = {
            let mut tree = XmlParser::new(CHAPTER_HTML_BLOCK_ONLY).parse();
            tree.wrap_lost_inlines();
            marker_offsets_from_tree(tree, start_offset)
        };

        let h5_markers = {
            let mut tree = parse_xml(CHAPTER_HTML_BLOCK_ONLY);
            tree.wrap_lost_inlines();
            marker_offsets_from_tree(tree, start_offset)
        };

        assert!(
            !xml_markers.is_empty(),
            "no Marker commands produced — check id attributes"
        );
        assert_eq!(
            xml_markers, h5_markers,
            "Marker offsets differ between XmlParser and parse_xml\n\
             XmlParser: {xml_markers:?}\n\
             xml5ever: {h5_markers:?}"
        );
    }

    /// Drive `Engine::build_display_list` directly for a pre-parsed tree and
    /// collect all `DrawCommand::Marker` offsets.  Uses a no-op resource
    /// fetcher since the test chapter has no external assets.
    fn marker_offsets_from_tree(tree: XmlTree, start_offset: usize) -> Vec<usize> {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        struct NoopFetcher;
        impl ResourceFetcher for NoopFetcher {
            fn fetch(&mut self, _name: &str) -> Result<Vec<u8>, Error> {
                Ok(Vec::new())
            }
        }

        let mut engine = Engine::new(root_dir);
        engine.layout(600, 800, 12.0, 265);

        let rect = engine.rect();
        let mut draw_state = DrawState {
            position: rect.min,
            ..Default::default()
        };
        let root_data = RootData {
            start_offset,
            spine_dir: PathBuf::default(),
            rect,
        };
        let stylesheet = StyleSheet::new();
        let style = StyleData {
            font_size: engine.font_size,
            line_height: crate::unit::pt_to_px(engine.line_height * engine.font_size, engine.dpi)
                .round() as i32,
            text_align: engine.text_align,
            start_x: rect.min.x,
            end_x: rect.max.x,
            width: rect.max.x - rect.min.x,
            ..Default::default()
        };
        let loop_context = LoopContext::default();
        let mut pages: Vec<Page> = vec![Vec::new()];

        if let Some(body) = tree.root().find("body") {
            engine.build_display_list(
                body,
                &style,
                &loop_context,
                &stylesheet,
                &root_data,
                &mut NoopFetcher,
                &mut draw_state,
                &mut pages,
            );
        }

        collect_marker_offsets(&pages)
    }
    fn setup_epub() -> EpubDocumentFile {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        let epub_path = root_dir.join("docs/book/epub/Cadmus Documentation.epub");
        let mut doc =
            EpubDocumentFile::new(&epub_path, &root_dir).expect("failed to open test epub");
        doc.engine.layout(600, 800, 12.0, 265);
        doc.engine.set_margin_width(3);
        doc.engine.load_fonts_from(root_dir);
        doc
    }

    #[test]
    fn epub_type_toc_matches_a_whitespace_separated_token() {
        assert!(super::opf::epub_type_has_toc("toc"));
        assert!(super::opf::epub_type_has_toc("landmarks toc"));
        assert!(!super::opf::epub_type_has_toc("landmarks"));
        assert!(!super::opf::epub_type_has_toc("tocpage"));
    }

    #[test]
    fn blank_toc_titles_do_not_count_as_a_usable_toc() {
        let blank = TocEntry {
            title: "  ".into(),
            location: Location::Exact(0),
            index: 0,
            children: Vec::new(),
        };
        assert!(!toc_entries_have_title(std::slice::from_ref(&blank)));

        let nested = TocEntry {
            title: String::new(),
            location: Location::Exact(0),
            index: 0,
            children: vec![TocEntry {
                title: "Chapter I".into(),
                location: Location::Exact(1),
                index: 1,
                children: Vec::new(),
            }],
        };
        assert!(toc_entries_have_title(std::slice::from_ref(&nested)));
    }

    /// Packages that ship both an NCX and an EPUB 3 nav must use the nav.
    /// The fixture's NCX only has "Part One from NCX"; the chapters live in nav.xhtml.
    #[test]
    fn nav_toc_is_preferred_over_flat_ncx() {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        let epub_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/document/tests/fixtures/nav-preferred.epub");
        let mut doc = EpubDocumentFile::new(&epub_path, &root_dir).expect("failed to open fixture");
        let toc = doc.toc().expect("fixture has a toc");

        assert!(
            toc.iter().all(|entry| entry.title != "Part One from NCX"),
            "NCX was used instead of the nav document: {toc:?}"
        );
        let part = toc
            .iter()
            .find(|entry| entry.title == "Part One")
            .expect("nav part title");
        assert!(
            part.children.iter().any(|entry| entry.title == "Chapter I"),
            "nav chapter was dropped: {part:?}"
        );
    }

    /// A package whose only table of contents is an NCX (no `properties="nav"`
    /// item) must keep nested and third-level `navPoint`s.
    #[test]
    fn nested_ncx_nav_points_are_kept_in_toc() {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        let epub_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/document/tests/fixtures/nested-ncx.epub");
        let mut doc = EpubDocumentFile::new(&epub_path, &root_dir).expect("failed to open fixture");
        let toc = doc.toc().expect("fixture has an NCX table of contents");

        assert_eq!(toc.len(), 1, "expected one top-level NCX entry: {toc:?}");
        let part = &toc[0];
        assert_eq!(part.title, "Part One");
        let chapter = part
            .children
            .iter()
            .find(|entry| entry.title == "Chapter I")
            .expect("nested NCX navPoint was dropped");
        let section = chapter
            .children
            .iter()
            .find(|entry| entry.title == "Section A")
            .expect("third-level NCX navPoint was dropped");
        assert!(
            matches!(&section.location, Location::Uri(uri) if uri.ends_with("chapter.xhtml#sec-a")),
            "section must resolve to its in-book anchor, got {:?}",
            section.location
        );

        let html = crate::document::toc_as_html(&toc, usize::MAX);
        let mut view = crate::document::html::HtmlDocument::new_from_memory(&html, &root_dir);
        view.layout(600, 800, 12.0, 265);
        view.set_margin_width(3);
        let rendered = rendered_toc_text(&mut view);

        assert!(
            rendered.contains("ChapterI"),
            "nested TOC entry was not drawn; word spans omit the spaces between words. rendered={rendered}"
        );
        assert!(
            rendered.contains("SectionA"),
            "third-level TOC entry was not drawn; word spans omit the spaces between words. rendered={rendered}"
        );
    }

    /// Concatenate the text of every page of a rendered TOC document.
    fn rendered_toc_text(view: &mut impl Document) -> String {
        let mut rendered = String::new();
        let mut loc = Location::Exact(0);
        let mut seen = std::collections::HashSet::new();
        while let Some((words, offset)) = view.words(loc.clone()) {
            if !seen.insert(offset) {
                break;
            }
            for word in words {
                rendered.push_str(&word.text);
            }
            loc = Location::Next(offset);
        }
        rendered
    }

    #[test]
    fn next_location_advances_to_next_spine_chapter() {
        let mut doc = setup_epub();

        let first_offset = doc
            .resolve_location(Location::Exact(0))
            .expect("should resolve offset 0");

        let last_page_offset = doc
            .cache
            .get(&0)
            .and_then(|dl| dl.last())
            .and_then(|page| page.first())
            .map(|dc| dc.offset())
            .expect("spine[0] last page has offset");

        let next_offset = doc
            .resolve_location(Location::Next(last_page_offset))
            .expect("navigating past last page of spine[0] should return Some");

        let (next_index, _) = doc
            .vertebra_coordinates(next_offset)
            .expect("next offset maps to spine");

        assert_eq!(
            next_index, 1,
            "navigating next from last page of spine[0] (offset={}) should land on spine[1], got spine[{}] offset={}",
            first_offset, next_index, next_offset
        );
    }

    #[test]
    fn first_spine_chapter_produces_pages_with_text() {
        let mut doc = setup_epub();

        let display_list = doc.build_display_list(0, 0);

        assert!(
            display_list.len() > 1,
            "expected multiple pages, got {}",
            display_list.len()
        );

        let has_text = display_list.iter().any(|page| {
            page.iter()
                .any(|cmd| matches!(cmd, DrawCommand::Text(_) | DrawCommand::ExtraText(_)))
        });
        assert!(has_text, "no text draw commands found across all pages");
    }

    #[test]
    fn next_page_exists_from_start() {
        let mut doc = setup_epub();

        let first_offset = doc
            .resolve_location(Location::Exact(0))
            .expect("offset 0 must resolve to a page");
        let next_offset = doc
            .resolve_location(Location::Next(first_offset))
            .expect("a next page must exist from the start of the book");

        assert!(
            next_offset > first_offset,
            "next page offset {next_offset} must follow the first page offset {first_offset}"
        );
    }

    /// Reproduces https://github.com/baskerville/plato/issues/426:
    /// EPUB files from royallib.com wrap block elements inside inline `<span>`
    /// ancestors. The engine's `has_blocks` check only looks at direct children,
    /// so the outer `<span>` appears inline-only, `gather_inline_material`
    /// recurses into it, and the nested `<div>`/`<p>` bodies are silently
    /// dropped — only the chapter title renders.
    ///
    /// Spine index 39 is OPS/ch1-38.xhtml. Its body starts with:
    ///   <span><span><span id="id90">
    ///     <div class="title6"><p>"Коса" жизни</p></div>
    ///     <p>Георгий Гамов озаглавил …</p>
    ///   …
    /// The first body paragraph is the canary: if block-in-inline
    /// promotion is broken, gather_inline_material swallows the <p>
    /// nodes and this text never appears in any DrawCommand.
    #[test]
    fn royallib_block_in_inline_renders_body_paragraphs() {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let epub_path =
            manifest_dir.join("src/document/tests/fixtures/royallib-block-in-inline.epub");

        let mut doc =
            EpubDocumentFile::new(&epub_path, &root_dir).expect("failed to open royallib epub");
        doc.engine.layout(600, 800, 12.0, 265);
        doc.engine.set_margin_width(3);
        doc.engine.load_fonts_from(root_dir);

        let display_list = doc.build_display_list(39, 0);

        let rendered_text: String = display_list
            .iter()
            .flat_map(|page| page.iter())
            .filter_map(|cmd| match cmd {
                DrawCommand::Text(tc) | DrawCommand::ExtraText(tc) => Some(tc.text.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            rendered_text.contains("Георгий") && rendered_text.contains("Гамов"),
            "body paragraph text not rendered — block-in-inline content was silently dropped",
        );
    }

    #[test]
    fn all_spine_chapters_produce_content() {
        let mut doc = setup_epub();

        let spine_len = doc.spine.len();
        assert!(spine_len > 0, "spine is empty");

        let mut start_offset = 0;
        for i in 0..spine_len {
            let display_list = doc.build_display_list(i, start_offset);
            assert!(
                !display_list.is_empty(),
                "spine chapter {} produced zero pages",
                i
            );
            let has_content = display_list.iter().any(|page| !page.is_empty());
            assert!(has_content, "spine chapter {} has only empty pages", i);
            start_offset += doc.spine[i].size;
        }
    }
    #[test]
    fn documentation_epub_opens_with_nested_toc() {
        fn find_toc<'a>(entries: &'a [TocEntry], title: &str) -> Option<&'a TocEntry> {
            for entry in entries {
                if entry.title == title {
                    return Some(entry);
                }
                if let Some(found) = find_toc(&entry.children, title) {
                    return Some(found);
                }
            }
            None
        }

        fn assert_locations(doc: &EpubDocumentFile, entries: &[TocEntry]) {
            for entry in entries {
                if let Location::Uri(uri) = &entry.location {
                    let target = uri.split('#').next().unwrap_or(uri);
                    assert!(
                        doc.spine.iter().any(|chunk| chunk.path.ends_with(target)),
                        "toc entry '{}' does not reach a chapter: {uri}",
                        entry.title
                    );
                }
                assert_locations(doc, &entry.children);
            }
        }

        let mut doc = setup_epub();
        assert_eq!(doc.title().as_deref(), Some("Cadmus Documentation"));
        let toc = doc.toc().expect("built documentation must have a toc");
        for title in [
            "Overview",
            "User guide",
            "Contributor guide",
            "Architecture decisions",
            "Investigations",
            "Changelog",
        ] {
            assert!(
                find_toc(&toc, title).is_some(),
                "missing toc entry '{title}': {toc:?}"
            );
        }
        let user_guide = find_toc(&toc, "User guide").expect("user guide entry");
        let installation =
            find_toc(&user_guide.children, "Installation").expect("nested installation entry");
        assert!(
            find_toc(&installation.children, "Test builds").is_some(),
            "third-level toc entry is missing"
        );
        assert_locations(&doc, &toc);
    }

    /// Build a minimal in-memory zip with arbitrary named entries and return it
    /// as a `ZipArchive` ready for `build_spine`.
    fn zip_with_entries(entries: &[(&str, &[u8])]) -> ZipArchive<std::io::Cursor<Vec<u8>>> {
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let opts = SimpleFileOptions::default();
        for (name, data) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        ZipArchive::new(zip.finish().unwrap()).unwrap()
    }

    fn manifest_entry(id: &str, href: &str) -> ManifestEntry {
        ManifestEntry {
            id: id.to_string(),
            href: href.to_string(),
            media_type: "application/xhtml+xml".to_string(),
            properties: String::new(),
        }
    }

    #[test]
    fn build_spine_resolves_all_entries_in_order() {
        let ch1 = b"chapter one content";
        let ch2 = b"chapter two content longer";
        let mut archive = zip_with_entries(&[("OEBPS/ch1.xhtml", ch1), ("OEBPS/ch2.xhtml", ch2)]);

        let manifest = vec![
            manifest_entry("id1", "ch1.xhtml"),
            manifest_entry("id2", "ch2.xhtml"),
        ];
        let idrefs = vec!["id1".to_string(), "id2".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 2);
        assert_eq!(spine[0].path, "OEBPS/ch1.xhtml");
        assert_eq!(spine[0].size, ch1.len());
        assert_eq!(spine[1].path, "OEBPS/ch2.xhtml");
        assert_eq!(spine[1].size, ch2.len());
    }

    /// The manifest lists `ch2` before `ch1`, but the spine references `ch1`
    /// first, so the spine order must win.
    #[test]
    fn build_spine_preserves_spine_order_not_manifest_order() {
        let mut archive =
            zip_with_entries(&[("OEBPS/ch1.xhtml", b"a"), ("OEBPS/ch2.xhtml", b"bb")]);

        let manifest = vec![
            manifest_entry("id2", "ch2.xhtml"),
            manifest_entry("id1", "ch1.xhtml"),
        ];
        let idrefs = vec!["id1".to_string(), "id2".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 2);
        assert_eq!(spine[0].path, "OEBPS/ch1.xhtml");
        assert_eq!(spine[1].path, "OEBPS/ch2.xhtml");
    }

    /// `ghost` has no matching manifest entry, so the spine must skip it.
    #[test]
    fn build_spine_skips_idref_with_no_manifest_entry() {
        let mut archive = zip_with_entries(&[("OEBPS/ch1.xhtml", b"content")]);

        let manifest = vec![manifest_entry("id1", "ch1.xhtml")];
        let idrefs = vec!["id1".to_string(), "ghost".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 1);
        assert_eq!(spine[0].path, "OEBPS/ch1.xhtml");
    }

    /// The manifest references `ch2.xhtml` but it is not in the zip, so the
    /// spine must skip it.
    #[test]
    fn build_spine_skips_entry_absent_from_archive() {
        let mut archive = zip_with_entries(&[("OEBPS/ch1.xhtml", b"content")]);

        let manifest = vec![
            manifest_entry("id1", "ch1.xhtml"),
            manifest_entry("id2", "ch2.xhtml"),
        ];
        let idrefs = vec!["id1".to_string(), "id2".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 1, "missing archive entry should be skipped");
        assert_eq!(spine[0].path, "OEBPS/ch1.xhtml");
    }

    /// The OPF parser already decodes `&amp;amp;` to `&amp;`, which is also the archive
    /// entry name. A second entity decode would look for `chapter&.xhtml` and drop the
    /// chapter from the spine.
    #[test]
    fn build_spine_resolves_href_with_escaped_ampersand() {
        let content = b"escaped ampersand chapter";
        let mut archive = zip_with_entries(&[("OEBPS/chapter&amp;.xhtml", content)]);

        let manifest = vec![manifest_entry("id1", "chapter&amp;.xhtml")];
        let idrefs = vec!["id1".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 1, "escaped ampersand href must resolve");
        assert_eq!(spine[0].path, "OEBPS/chapter&amp;.xhtml");
        assert_eq!(spine[0].size, content.len());
    }

    /// The manifest href percent-encodes a space as `%20`, which must decode
    /// to the archive entry name.
    #[test]
    fn build_spine_decodes_percent_encoded_href() {
        let mut archive = zip_with_entries(&[("OEBPS/chapter one.xhtml", b"hello")]);

        let manifest = vec![manifest_entry("id1", "chapter%20one.xhtml")];
        let idrefs = vec!["id1".to_string()];
        let parent = Path::new("OEBPS");

        let spine = build_spine(&mut archive, &manifest, &idrefs, parent);

        assert_eq!(spine.len(), 1);
        assert_eq!(spine[0].path, "OEBPS/chapter one.xhtml");
    }

    /// A nav document whose name contains an escaped ampersand must resolve to
    /// the archive entry the OPF names. The parser already decoded the manifest
    /// value to `nav&amp;.xhtml`, so expanding entities again would look for
    /// `nav&.xhtml`, miss, and leave the book without a table of contents.
    #[test]
    fn toc_resolves_nav_entry_with_escaped_ampersand() {
        let root_dir = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for epub tests"),
        );

        let container: &[u8] = br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;
        let opf: &[u8] = br#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata/>
  <manifest>
    <item id="nav" href="nav&amp;amp;.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="chapter.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
        let nav: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <body>
    <nav epub:type="toc">
      <ol><li><a href="chapter.xhtml">Only chapter</a></li></ol>
    </nav>
  </body>
</html>"#;
        let chapter: &[u8] = b"<html><body><p>Chapter text.</p></body></html>";

        let archive = zip_with_entries(&[
            ("META-INF/container.xml", container),
            ("OEBPS/content.opf", opf),
            ("OEBPS/nav&amp;.xhtml", nav),
            ("OEBPS/chapter.xhtml", chapter),
        ]);

        let mut doc = EpubDocument::from_archive(archive, &root_dir).expect("epub should open");
        let toc = doc.toc().expect("nav toc should resolve");

        assert_eq!(toc.len(), 1, "expected the nav table of contents");
        assert_eq!(toc[0].title, "Only chapter");
    }
}
