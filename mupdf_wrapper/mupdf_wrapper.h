#ifndef MUPDF_WRAPPER_H
#define MUPDF_WRAPPER_H

#include <mupdf/fitz.h>

/* Each function below wraps the named MuPDF call in fz_try/fz_catch so that
 * MuPDF exceptions (longjmp) never unwind through Rust frames. */

/* Wraps fz_open_document. Returns NULL on failure. */
fz_document *mp_open_document(fz_context *ctx, char *path);

/* Wraps fz_open_document_with_stream. Returns NULL on failure. */
fz_document *mp_open_document_with_stream(fz_context *ctx, const char *kind,
                                          fz_stream *stream);

/* Wraps fz_open_document. Returns NULL on failure and copies the caught
 * message into err_buf (NUL-terminated, truncated to err_buf_len - 1). */
fz_document *mp_open_document_with_error(fz_context *ctx, char *path,
                                         char *err_buf, int err_buf_len);

/* Wraps fz_load_page. Returns NULL on failure. */
fz_page *mp_load_page(fz_context *ctx, fz_document *doc, int pageno);

/* Wraps fz_load_outline. Returns NULL on failure. */
fz_outline *mp_load_outline(fz_context *ctx, fz_document *doc);

/* Wraps fz_load_links. Returns NULL on failure. */
fz_link *mp_load_links(fz_context *ctx, fz_page *page);

/* Wraps fz_count_pages. Returns -1 on failure. */
int mp_count_pages(fz_context *ctx, fz_document *doc);

/* Wraps fz_page_number_from_location. Returns -1 on failure. */
int mp_page_number_from_location(fz_context *ctx, fz_document *doc,
                                 fz_location loc);

/* Wraps fz_new_pixmap_from_page. Returns NULL on failure. */
fz_pixmap *mp_new_pixmap_from_page(fz_context *ctx, fz_page *page,
                                   fz_matrix mat, fz_colorspace *cs,
                                   int alpha);

/* Wraps fz_new_stext_page_from_page. Returns NULL on failure. */
fz_stext_page *mp_new_stext_page_from_page(fz_context *ctx, fz_page *page,
                                           fz_stext_options *options);

#endif
