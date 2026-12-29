//! Matcher for Cloudflare `_redirects` static-site rules.

use http::StatusCode;
use std::path::Path;

/// Rules parsed from a site's `_redirects` file, in file order.
#[derive(Default)]
pub(super) struct Redirects(Vec<Rule>);

struct Rule {
    from: Vec<String>,
    to: String,
    status: StatusCode,
}

impl Redirects {
    /// Rules this server cannot apply are skipped with a warning.
    pub(super) fn parse(text: &str) -> Redirects {
        let mut rules = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = strip_comment(line).trim();
            if line.is_empty() {
                continue;
            }
            match parse_rule(line) {
                Some(rule) => rules.push(rule),
                None => {
                    tracing::warn!(line = index + 1, rule = line, "unsupported _redirects rule")
                }
            }
        }
        Redirects(rules)
    }

    /// Reads `_redirects` in the site root `root`; no file means no rules.
    pub(super) async fn load(root: &Path) -> Redirects {
        let path = root.join("_redirects");
        match tokio::fs::read_to_string(&path).await {
            Ok(text) => Redirects::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Redirects::default(),
            Err(error) => {
                tracing::warn!(error = %error, path = %path.display(), "reading _redirects failed");
                Redirects::default()
            }
        }
    }

    /// Status and target of the first rule in file order that matches, the order
    /// Cloudflare uses. `path` is compared as sent, without percent-decoding.
    pub(super) fn find(&self, path: &str) -> Option<(StatusCode, String)> {
        let segments: Vec<&str> = path.split('/').collect();
        for rule in &self.0 {
            if let Some(location) = rule.apply(&segments) {
                return Some((rule.status, location));
            }
        }
        None
    }
}

impl Rule {
    fn apply(&self, path: &[&str]) -> Option<String> {
        let star = self.from.last().is_some_and(|segment| segment == "*");
        let fixed = if star {
            self.from.len() - 1
        } else {
            self.from.len()
        };
        if star {
            if path.len() < self.from.len() {
                return None;
            }
        } else if path.len() != self.from.len() {
            return None;
        }
        let mut captures: Vec<(&str, &str)> = Vec::new();
        for (pattern, segment) in self.from[..fixed].iter().zip(path) {
            if let Some(name) = pattern.strip_prefix(':') {
                if segment.is_empty() {
                    return None;
                }
                captures.push((name, segment));
            } else if pattern != segment {
                return None;
            }
        }
        let splat = star.then(|| path[fixed..].join("/"));
        if let Some(splat) = &splat {
            captures.push(("splat", splat.as_str()));
        }
        Some(expand(&self.to, &captures))
    }
}

fn strip_comment(line: &str) -> &str {
    let mut previous_whitespace = false;
    for (index, ch) in line.char_indices() {
        if ch == '#' && previous_whitespace {
            return &line[..index];
        }
        previous_whitespace = ch.is_whitespace();
    }
    line
}

fn parse_rule(line: &str) -> Option<Rule> {
    let mut tokens = line.split_whitespace();
    let from = tokens.next()?;
    let to = tokens.next()?;
    let status = match tokens.next() {
        Some(token) => allowed_status(token)?,
        None => StatusCode::FOUND,
    };
    if tokens.next().is_some() || !path_like(from) || !path_like(to) {
        return None;
    }
    let segments: Vec<String> = from.split('/').map(str::to_string).collect();
    validate_from(&segments)?;
    Some(Rule {
        from: segments,
        to: to.to_string(),
        status,
    })
}

fn allowed_status(token: &str) -> Option<StatusCode> {
    match token.parse::<u16>().ok()? {
        200 => Some(StatusCode::OK),
        301 => Some(StatusCode::MOVED_PERMANENTLY),
        302 => Some(StatusCode::FOUND),
        303 => Some(StatusCode::SEE_OTHER),
        307 => Some(StatusCode::TEMPORARY_REDIRECT),
        308 => Some(StatusCode::PERMANENT_REDIRECT),
        _ => None,
    }
}

fn path_like(value: &str) -> bool {
    value.starts_with('/') && !value.starts_with("//")
}

fn validate_from(segments: &[String]) -> Option<()> {
    let last = segments.len().checked_sub(1)?;
    for (index, segment) in segments.iter().enumerate() {
        if segment == "*" {
            if index != last {
                return None;
            }
        } else if let Some(name) = segment.strip_prefix(':') {
            if !valid_placeholder_name(name) {
                return None;
            }
        } else if segment.contains(':') || segment.contains('*') {
            return None;
        }
    }
    Some(())
}

fn valid_placeholder_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn expand(to: &str, captures: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(to.len());
    let mut rest = to;
    while let Some((index, _)) = rest.char_indices().find(|(_, ch)| *ch == ':') {
        out.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let name_end = after
            .char_indices()
            .find(|(_, ch)| !(*ch == '_' || ch.is_ascii_alphanumeric()))
            .map(|(offset, _)| offset)
            .unwrap_or(after.len());
        let name = &after[..name_end];
        if name.is_empty() {
            out.push(':');
            rest = after;
            continue;
        }
        if let Some((_, value)) = captures.iter().find(|(key, _)| *key == name) {
            out.push_str(value);
        } else {
            out.push(':');
            out.push_str(name);
        }
        rest = &after[name_end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::Redirects;
    use http::StatusCode;

    #[test]
    fn first_matching_rule_wins() {
        let rules = Redirects::parse("/a /first 302\n/a /second 301\n");
        assert_eq!(
            rules.find("/a"),
            Some((StatusCode::FOUND, "/first".to_string()))
        );
    }

    #[test]
    fn placeholder_never_matches_an_empty_segment() {
        let rules = Redirects::parse("/:locale/companion/* /:locale/guide/companion/:splat 302\n");
        assert_eq!(rules.find("//companion/x"), None);
        assert_eq!(
            rules.find("/fr/companion/x"),
            Some((StatusCode::FOUND, "/fr/guide/companion/x".to_string()))
        );
    }

    #[test]
    fn splat_matches_empty_and_multiple_segments() {
        let rules = Redirects::parse("/guide/* /en/guide/:splat 302\n");
        assert_eq!(
            rules.find("/guide/"),
            Some((StatusCode::FOUND, "/en/guide/".to_string()))
        );
        assert_eq!(
            rules.find("/guide/a/b"),
            Some((StatusCode::FOUND, "/en/guide/a/b".to_string()))
        );
        assert_eq!(rules.find("/guide"), None);
    }

    #[test]
    fn captured_text_is_not_expanded_again() {
        let rules = Redirects::parse("/old/* /new/:splat 302\n/:locale/x /:locale/:locale2 302\n");
        assert_eq!(
            rules.find("/old/:splat"),
            Some((StatusCode::FOUND, "/new/:splat".to_string()))
        );
        assert_eq!(
            rules.find("/en/x"),
            Some((StatusCode::FOUND, "/en/:locale2".to_string()))
        );
    }

    #[test]
    fn comments_and_invalid_lines_are_skipped() {
        let rules = Redirects::parse(
            "\
# a comment
/ok /yes 301
/inline /target 302 # trailing comment
/not-a-path 302
/bad-scheme //host 302
/too /many tokens here
/bad-status /target 404
/partial:name /target 302
/star/*/x /target 302
",
        );
        assert_eq!(rules.0.len(), 2);
        assert_eq!(
            rules.find("/ok"),
            Some((StatusCode::MOVED_PERMANENTLY, "/yes".to_string()))
        );
        assert_eq!(
            rules.find("/inline"),
            Some((StatusCode::FOUND, "/target".to_string()))
        );
    }

    #[test]
    fn trailing_slash_is_significant() {
        let rules = Redirects::parse("/a /b\n");
        assert_eq!(
            rules.find("/a"),
            Some((StatusCode::FOUND, "/b".to_string()))
        );
        assert_eq!(rules.find("/a/"), None);
    }

    #[test]
    fn the_shipped_redirects_file_parses_every_rule() {
        let text = include_str!("../../../../website/public/_redirects");
        let rules = Redirects::parse(text);
        let expected = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .count();
        assert_eq!(rules.0.len(), expected);
    }
}
