//! Language-code normalisation for matching books with dictionaries.

use isolang::Language;

/// Converts ISO 639-2 bibliographic codes to their terminologic codes.
///
/// ISO 639-2 gives twenty languages two three-letter codes. The bibliographic
/// code follows the English name, such as `ger` or `fre`. The terminologic
/// code follows the language's own name, such as `deu` or `fra`. Books may use
/// either, while `isolang` only knows the terminologic codes, so a German book
/// marked `ger` would otherwise not match German dictionaries.
fn terminologic_code(code: &str) -> &str {
    match code {
        "alb" => "sqi",
        "arm" => "hye",
        "baq" => "eus",
        "bur" => "mya",
        "chi" => "zho",
        "cze" => "ces",
        "dut" => "nld",
        "fre" => "fra",
        "geo" => "kat",
        "ger" => "deu",
        "gre" => "ell",
        "ice" => "isl",
        "mac" => "mkd",
        "mao" => "mri",
        "may" => "msa",
        "per" => "fas",
        "rum" => "ron",
        "slo" => "slk",
        "tib" => "bod",
        "wel" => "cym",
        other => other,
    }
}

/// Normalise a language code to its primary subtag and ISO 639-1 code when one exists.
pub(crate) fn normalize(code: &str) -> Option<String> {
    let primary = code.trim().split(['-', '_']).next()?;
    if primary.is_empty() {
        return None;
    }
    let lowered = primary.to_ascii_lowercase();
    let canonical = terminologic_code(&lowered);
    let language = Language::from_639_3(canonical).or_else(|| Language::from_639_1(canonical))?;
    Some(
        language
            .to_639_1()
            .unwrap_or_else(|| language.to_639_3())
            .to_string(),
    )
}

/// Return whether any dictionary language matches the book's language.
///
/// Codes the user typed by hand may not be valid ISO codes, so those fall back
/// to a case-insensitive comparison instead of dropping the dictionary.
pub(crate) fn matches(book: &str, dictionary: &[String]) -> bool {
    let book_normalized = normalize(book);
    dictionary
        .iter()
        .any(|code| match (book_normalized.as_deref(), normalize(code)) {
            (Some(book), Some(dictionary)) => book == dictionary,
            _ => {
                let book = book.trim();
                let code = code.trim();
                !book.is_empty() && !code.is_empty() && book.eq_ignore_ascii_case(code)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::{matches, normalize};

    #[test]
    fn normalizes_language_codes_to_iso_639_1() {
        assert_eq!(normalize("en-GB").as_deref(), Some("en"));
        assert_eq!(normalize("eng").as_deref(), Some("en"));
        assert_eq!(normalize("deu").as_deref(), Some("de"));
        assert_eq!(normalize("ger").as_deref(), Some("de"));
        assert_eq!(normalize("EN_us").as_deref(), Some("en"));
    }

    #[test]
    fn keeps_codes_without_iso_639_1() {
        assert_eq!(normalize("cmn").as_deref(), Some("cmn"));
    }

    #[test]
    fn rejects_empty_and_unknown_codes() {
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("   "), None);
        assert_eq!(normalize("garbage-language"), None);
        assert_eq!(normalize("zzz"), None);
    }

    #[test]
    fn matches_normalized_codes() {
        let dictionary = vec!["eng".to_string(), "fre".to_string()];
        assert!(matches("en-GB", &dictionary));
        assert!(matches("fr", &dictionary));
        assert!(!matches("de", &dictionary));
    }

    #[test]
    fn matches_unrecognized_codes_case_insensitively() {
        let dictionary = vec!["Klingon".to_string()];
        assert!(matches("klingon", &dictionary));
        assert!(!matches("en", &dictionary));
    }
}
