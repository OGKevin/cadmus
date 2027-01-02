use super::mupdf_sys::*;

use super::{BoundedText, Document, Location, TextLocation, TocEntry};
use super::{chapter, chapter_relative};
use crate::framebuffer::Pixmap;
use crate::geom::{Boundary, CycleDir};
use crate::metadata::TextAlign;
use crate::unit::pt_to_px;
use std::char;
use std::ffi::{CStr, CString};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::rc::Rc;
use std::slice;
use thiserror::Error;
use tracing::error;

const USER_STYLESHEET: &str = "css/html-user.css";

/// MuPDF metadata key for the document title, validated as a NUL-terminated string at compile time.
const META_TITLE: &CStr = match CStr::from_bytes_with_nul(FZ_META_INFO_TITLE) {
    Ok(key) => key,
    Err(_) => panic!("FZ_META_INFO_TITLE must be NUL-terminated"),
};

/// MuPDF metadata key for the document author, validated as a NUL-terminated string at compile time.
const META_AUTHOR: &CStr = match CStr::from_bytes_with_nul(FZ_META_INFO_AUTHOR) {
    Ok(key) => key,
    Err(_) => panic!("FZ_META_INFO_AUTHOR must be NUL-terminated"),
};

/// Error returned when MuPDF fails to open a document.
#[derive(Debug, Error)]
pub enum PdfOpenError {
    #[error("MuPDF error: {0}")]
    MuPdf(String),
    #[error("MuPDF returned no error message")]
    Unknown,
}

impl From<fz_rect> for Boundary {
    fn from(rect: fz_rect) -> Boundary {
        Boundary {
            min: vec2!(rect.x0, rect.y0),
            max: vec2!(rect.x1, rect.y1),
        }
    }
}

struct PdfContext(*mut fz_context);

pub struct PdfOpener(Rc<PdfContext>);

pub struct PdfDocument {
    ctx: Rc<PdfContext>,
    doc: *mut fz_document,
}

pub struct PdfPage<'a> {
    ctx: Rc<PdfContext>,
    page: *mut fz_page,
    index: usize,
    _doc: &'a PdfDocument,
}

impl PdfOpener {
    #[cfg_attr(feature = "tracing", tracing::instrument)]
    pub fn new() -> Option<PdfOpener> {
        unsafe {
            let ctx = fz_new_context_imp(
                ptr::null(),
                ptr::null(),
                CACHE_SIZE,
                FZ_VERSION.as_ptr() as *const libc::c_char,
            );

            if ctx.is_null() {
                None
            } else {
                fz_register_document_handlers(ctx);
                Some(PdfOpener(Rc::new(PdfContext(ctx))))
            }
        }
    }

    /// Opens a document from `path`.
    ///
    /// TODO(OGKevin): atm, if the path does not exist, this yields an unhandled exception:
    /// warning: UNHANDLED EXCEPTION!
    /// system error: cannot open /home/kevin/code/github.com/ogkevin/plato/icons/.svg: No such file or directory
    /// This should be handled gracefully, but not sure what the consequences are for returning an error.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, path), fields(path = %path.as_ref().display())))]
    pub fn open<P: AsRef<Path>>(&self, path: P) -> Result<PdfDocument, PdfOpenError> {
        tracing::trace!(path = %path.as_ref().display(), "Opening PDF document");

        #[cfg(debug_assertions)]
        {
            let exists = path.as_ref().exists();
            tracing::trace!(path = %path.as_ref().display(), "Path exists: {}", exists);
            if !exists {
                tracing::warn!(path = %path.as_ref().display(), "Path does not exist");
            }
        }

        unsafe {
            let c_path = CString::new(path.as_ref().as_os_str().as_bytes()).unwrap();
            let mut err_buf: [libc::c_char; 256] = [0; 256];
            let doc = mp_open_document_with_error(
                (self.0).0,
                c_path.as_ptr() as *mut libc::c_char,
                err_buf.as_mut_ptr(),
                err_buf.len() as libc::c_int,
            );
            if doc.is_null() {
                let msg = CStr::from_ptr(err_buf.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                Err(if msg.is_empty() {
                    PdfOpenError::Unknown
                } else {
                    PdfOpenError::MuPdf(msg)
                })
            } else {
                Ok(PdfDocument {
                    ctx: self.0.clone(),
                    doc,
                })
            }
        }
    }

    /// Opens a document from an in-memory buffer. `magic` is a filename or a MIME type.
    pub fn open_memory(&self, magic: &str, buf: &[u8]) -> Option<PdfDocument> {
        unsafe {
            let stream = fz_open_memory((self.0).0, buf.as_ptr(), buf.len());
            let c_magic = CString::new(magic).unwrap();
            let doc = mp_open_document_with_stream((self.0).0, c_magic.as_ptr(), stream);
            fz_drop_stream((self.0).0, stream);
            if doc.is_null() {
                None
            } else {
                Some(PdfDocument {
                    ctx: self.0.clone(),
                    doc,
                })
            }
        }
    }

    pub fn load_user_stylesheet(&mut self) {
        if let Ok(content) = fs::read_to_string(USER_STYLESHEET)
            .and_then(|s| CString::new(s).map_err(Into::into))
            .map_err(|e| {
                if e.kind() != ErrorKind::NotFound {
                    error!("{:#}", e)
                }
            })
        {
            unsafe { fz_set_user_css((self.0).0, content.as_ptr()) }
        }
    }
}

unsafe impl Send for PdfDocument {}
unsafe impl Sync for PdfDocument {}

impl PdfDocument {
    pub fn page(&self, index: usize) -> Option<PdfPage<'_>> {
        unsafe {
            let page = mp_load_page(self.ctx.0, self.doc, index as libc::c_int);
            if page.is_null() {
                None
            } else {
                Some(PdfPage {
                    ctx: self.ctx.clone(),
                    page,
                    index,
                    _doc: self,
                })
            }
        }
    }

    fn walk_toc(&self, outline: *mut fz_outline, index: &mut usize) -> Vec<TocEntry> {
        unsafe {
            let mut vec = Vec::new();
            let mut cur = outline;
            while !cur.is_null() {
                let num = mp_page_number_from_location(self.ctx.0, self.doc, (*cur).page);
                let location = if num > -1 {
                    Location::Exact(num as usize)
                } else if !(*cur).uri.is_null() {
                    let uri = CStr::from_ptr((*cur).uri).to_string_lossy().into_owned();
                    Location::Uri(uri)
                } else {
                    Location::Exact(0)
                };
                let title = if !(*cur).title.is_null() {
                    CStr::from_ptr((*cur).title).to_string_lossy().into_owned()
                } else {
                    "Untitled".to_string()
                };
                let current_index = *index;
                *index += 1;
                let children = if !(*cur).down.is_null() {
                    self.walk_toc((*cur).down, index)
                } else {
                    Vec::new()
                };
                vec.push(TocEntry {
                    title,
                    location,
                    index: current_index,
                    children,
                });
                cur = (*cur).next;
            }
            vec
        }
    }

    pub fn is_protected(&self) -> bool {
        unsafe { fz_needs_password(self.ctx.0, self.doc) == 1 }
    }

    fn metadata_cstr(&self, key: &CStr) -> Option<String> {
        unsafe {
            let mut buf: [libc::c_char; 256] = [0; 256];
            let len = fz_lookup_metadata(
                self.ctx.0,
                self.doc,
                key.as_ptr(),
                buf.as_mut_ptr(),
                buf.len(),
            );
            if len == -1 {
                None
            } else {
                Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
            }
        }
    }
}

impl Document for PdfDocument {
    fn dims(&self, index: usize) -> Option<(f32, f32)> {
        self.page(index).map(|page| page.dims())
    }

    fn pages_count(&self) -> usize {
        unsafe { mp_count_pages(self.ctx.0, self.doc) as usize }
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
            Location::LocalUri(_index, uri) => {
                let c_uri = CString::new(uri).unwrap();
                let dest = unsafe { fz_resolve_link_dest(self.ctx.0, self.doc, c_uri.as_ptr()) };
                if dest.loc.page.is_positive() {
                    Some(dest.loc.page as usize)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn pixmap(&mut self, loc: Location, scale: f32, samples: usize) -> Option<(Pixmap, usize)> {
        let index = self.resolve_location(loc)?;
        self.page(index)
            .and_then(|page| page.pixmap(scale, samples))
            .map(|pixmap| (pixmap, index))
    }

    fn toc(&mut self) -> Option<Vec<TocEntry>> {
        unsafe {
            let outline = mp_load_outline(self.ctx.0, self.doc);
            if outline.is_null() {
                None
            } else {
                let mut index = 0;
                let toc = self.walk_toc(outline, &mut index);
                fz_drop_outline(self.ctx.0, outline);
                Some(toc)
            }
        }
    }

    fn chapter<'a>(&mut self, offset: usize, toc: &'a [TocEntry]) -> Option<(&'a TocEntry, f32)> {
        chapter(offset, self.pages_count(), toc)
    }

    fn chapter_relative<'a>(
        &mut self,
        offset: usize,
        dir: CycleDir,
        toc: &'a [TocEntry],
    ) -> Option<&'a TocEntry> {
        chapter_relative(offset, dir, toc)
    }

    fn metadata(&self, key: &str) -> Option<String> {
        let key = CString::new(key)
            .map_err(|e| tracing::warn!(error = %e, "metadata key contains an interior NUL"))
            .ok()?;
        self.metadata_cstr(&key)
    }

    fn words(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        let index = self.resolve_location(loc)?;
        self.page(index)
            .and_then(|page| page.words())
            .map(|words| (words, index))
    }

    fn lines(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        let index = self.resolve_location(loc)?;
        self.page(index)
            .and_then(|page| page.lines())
            .map(|lines| (lines, index))
    }

    fn images(&mut self, loc: Location) -> Option<(Vec<Boundary>, usize)> {
        let index = self.resolve_location(loc)?;
        self.page(index)
            .and_then(|page| page.images())
            .map(|images| (images, index))
    }

    fn links(&mut self, loc: Location) -> Option<(Vec<BoundedText>, usize)> {
        let index = self.resolve_location(loc)?;
        self.page(index)
            .and_then(|page| page.links())
            .map(|links| (links, index))
    }

    fn title(&self) -> Option<String> {
        self.metadata_cstr(META_TITLE)
    }

    fn author(&self) -> Option<String> {
        self.metadata_cstr(META_AUTHOR)
    }

    fn is_reflowable(&self) -> bool {
        unsafe { fz_is_document_reflowable(self.ctx.0, self.doc) == 1 }
    }

    fn layout(&mut self, width: u32, height: u32, font_size: f32, dpi: u16) {
        let em = pt_to_px(font_size, dpi);
        unsafe {
            fz_layout_document(
                self.ctx.0,
                self.doc,
                width as libc::c_float,
                height as libc::c_float,
                em as libc::c_float,
            );
        }
    }

    fn set_text_align(&mut self, _text_align: TextAlign) {}

    fn set_font_family(&mut self, _family_name: &str, _search_path: &str) {}

    fn set_margin_width(&mut self, _width: i32) {}

    fn set_line_height(&mut self, _line_height: f32) {}

    fn set_hyphen_penalty(&mut self, _hyphen_penalty: i32) {}

    fn set_stretch_tolerance(&mut self, _stretch_tolerance: f32) {}

    fn set_ignore_document_css(&mut self, ignore: bool) {
        unsafe {
            fz_set_use_document_css(self.ctx.0, !ignore as libc::c_int);
        }
    }
}

impl<'a> PdfPage<'a> {
    pub fn images(&self) -> Option<Vec<Boundary>> {
        unsafe {
            let mut images: Vec<Boundary> = Vec::new();
            let mut opts = fz_stext_options {
                flags: FZ_STEXT_PRESERVE_IMAGES as libc::c_int,
                scale: 1.0,
                clip: fz_empty_rect,
                ..Default::default()
            };
            let tp = mp_new_stext_page_from_page(self.ctx.0, self.page, &mut opts);
            if tp.is_null() {
                return None;
            }

            let mut block = (*tp).first_block;

            while !block.is_null() {
                if (*block).type_ == FZ_STEXT_BLOCK_IMAGE as libc::c_int {
                    let bnd: Boundary = (*block).bbox.into();
                    images.retain(|img| !img.overlaps(&bnd));
                    images.push(bnd);
                }

                block = (*block).next;
            }

            fz_drop_stext_page(self.ctx.0, tp);
            Some(images)
        }
    }

    pub fn lines(&self) -> Option<Vec<BoundedText>> {
        unsafe {
            let mut lines = Vec::new();
            let tp = mp_new_stext_page_from_page(self.ctx.0, self.page, ptr::null_mut());
            if tp.is_null() {
                return None;
            }
            let mut offset = 0;
            let mut block = (*tp).first_block;

            while !block.is_null() {
                if (*block).type_ == FZ_STEXT_BLOCK_TEXT as libc::c_int {
                    let text_block = (*block).u.t;
                    let mut line = text_block.first_line;

                    while !line.is_null() {
                        let rect = (*line).bbox.into();
                        lines.push(BoundedText {
                            rect,
                            text: String::default(),
                            location: TextLocation::Static(self.index, offset),
                        });
                        offset += 1;
                        line = (*line).next;
                    }
                }

                block = (*block).next;
            }

            fz_drop_stext_page(self.ctx.0, tp);
            Some(lines)
        }
    }

    pub fn words(&self) -> Option<Vec<BoundedText>> {
        unsafe {
            let mut words = Vec::new();
            let tp = mp_new_stext_page_from_page(self.ctx.0, self.page, ptr::null_mut());
            if tp.is_null() {
                return None;
            }
            let mut block = (*tp).first_block;
            let mut offset = 0;

            while !block.is_null() {
                if (*block).type_ == FZ_STEXT_BLOCK_TEXT as libc::c_int {
                    let text_block = (*block).u.t;
                    let mut line = text_block.first_line;

                    while !line.is_null() {
                        let mut chr = (*line).first_char;
                        let mut text = String::default();
                        let mut rect = fz_empty_rect;

                        while !chr.is_null() {
                            while !chr.is_null() {
                                if let Some(c) = char::from_u32((*chr).c as u32) {
                                    if c.is_whitespace() {
                                        chr = (*chr).next;
                                        break;
                                    } else {
                                        let chr_rect = fz_rect_from_quad((*chr).quad);
                                        rect = fz_union_rect(rect, chr_rect);
                                        text.push(c);
                                    }
                                }
                                chr = (*chr).next;
                            }

                            if !text.is_empty() {
                                words.push(BoundedText {
                                    text: text.clone(),
                                    rect: rect.into(),
                                    location: TextLocation::Static(self.index, offset),
                                });
                                text.clear();
                                rect = fz_empty_rect;
                                offset += 1;
                            }
                        }

                        line = (*line).next;
                    }
                }

                block = (*block).next;
            }

            fz_drop_stext_page(self.ctx.0, tp);
            Some(words)
        }
    }

    pub fn links(&self) -> Option<Vec<BoundedText>> {
        unsafe {
            let links = mp_load_links(self.ctx.0, self.page);

            if links.is_null() {
                return None;
            }

            let mut link = links;
            let mut result = Vec::new();
            let mut offset = 0;

            while !link.is_null() {
                let text = CStr::from_ptr((*link).uri).to_string_lossy().into_owned();
                let rect = (*link).rect.into();
                result.push(BoundedText {
                    text,
                    rect,
                    location: TextLocation::Static(self.index, offset),
                });
                link = (*link).next;
                offset += 1;
            }

            fz_drop_link(self.ctx.0, links);

            Some(result)
        }
    }

    pub fn pixmap(&self, scale: f32, color_samples: usize) -> Option<Pixmap> {
        unsafe {
            let mat = fz_scale(scale as libc::c_float, scale as libc::c_float);
            let color_space = if color_samples == 1 {
                fz_device_gray(self.ctx.0)
            } else {
                fz_device_rgb(self.ctx.0)
            };
            let pixmap = mp_new_pixmap_from_page(self.ctx.0, self.page, mat, color_space, 0);
            if pixmap.is_null() {
                return None;
            }

            let width = (*pixmap).w as u32;
            let height = (*pixmap).h as u32;
            let len = color_samples * (width * height) as usize;
            let pixmap_data = slice::from_raw_parts((*pixmap).samples, len);
            let mut data = Vec::new();
            if data.try_reserve(len).is_err() {
                fz_drop_pixmap(self.ctx.0, pixmap);
                return None;
            }
            data.extend(pixmap_data);

            fz_drop_pixmap(self.ctx.0, pixmap);

            Some(Pixmap {
                width,
                height,
                samples: color_samples,
                data,
                clip: None,
            })
        }
    }

    pub fn boundary_box(&self) -> Option<Boundary> {
        unsafe {
            let mut rect = fz_empty_rect;
            let dev = fz_new_bbox_device(self.ctx.0, &mut rect);
            if dev.is_null() {
                None
            } else {
                fz_run_page(self.ctx.0, self.page, dev, fz_identity, ptr::null_mut());
                fz_close_device(self.ctx.0, dev);
                fz_drop_device(self.ctx.0, dev);
                Some(rect.into())
            }
        }
    }

    pub fn dims(&self) -> (f32, f32) {
        unsafe {
            let bounds = fz_bound_page(self.ctx.0, self.page);
            (
                (bounds.x1 - bounds.x0) as f32,
                (bounds.y1 - bounds.y0) as f32,
            )
        }
    }

    pub fn width(&self) -> f32 {
        let (width, _) = self.dims();
        width
    }

    pub fn height(&self) -> f32 {
        let (_, height) = self.dims();
        height
    }
}

impl Drop for PdfContext {
    fn drop(&mut self) {
        unsafe {
            fz_drop_context(self.0);
        }
    }
}

impl Drop for PdfDocument {
    fn drop(&mut self) {
        unsafe {
            fz_drop_document(self.ctx.0, self.doc);
        }
    }
}

impl<'a> Drop for PdfPage<'a> {
    fn drop(&mut self) {
        unsafe {
            fz_drop_page(self.ctx.0, self.page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_key_with_interior_nul_returns_none() {
        let opener = PdfOpener::new().expect("MuPDF context");
        let doc = opener
            .open_memory("text/html", b"<p>text</p>")
            .expect("HTML document");
        assert_eq!(doc.metadata("info:\0Title"), None);
    }
}
