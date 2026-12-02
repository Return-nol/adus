//! Small hand-written text helpers for requirement content (no HTML/regex dependency).

const BLOCK_TAGS: &[&str] = &[
    "div", "p", "br", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6",
];

fn decode_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "nbsp" => Some(' '),
        _ => {
            let num = name.strip_prefix('#')?;
            let code = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => num.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// Decodes the entities Azure/GitHub emit; unknown ones are kept verbatim.
pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| decode_entity(&rest[1..end]).map(|c| (c, end)));
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn line_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// HTML to plain text: block tags become line breaks, `li` gets a `- ` prefix, entities are
/// decoded, blank-line runs collapse to one and the result is trimmed.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&decode_entities(&rest[..i]));
        rest = &rest[i..];
        let is_tag = rest[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let Some(end) = rest.find('>').filter(|_| is_tag) else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let tag = rest[1..end].trim_start_matches('/');
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if BLOCK_TAGS.contains(&name.as_str()) {
            line_break(&mut out);
            if name == "li" && !rest[1..].starts_with('/') {
                out.push_str("- ");
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(&decode_entities(rest));

    let mut result = String::with_capacity(out.len());
    let mut blank = false;
    for line in out.lines().map(str::trim_end) {
        if line.is_empty() {
            blank = true;
            continue;
        }
        if blank && !result.is_empty() {
            result.push('\n');
        }
        blank = false;
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(line);
    }
    result.trim().to_string()
}

/// `href="…"` values and bare `http(s)://` URLs, entity-decoded, in order, deduplicated.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut push = |u: String| {
        if !u.is_empty() && !urls.contains(&u) {
            urls.push(u);
        }
    };
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let quoted = ["href=\"", "href='"]
            .into_iter()
            .find(|p| rest.starts_with(p));
        if let Some(prefix) = quoted {
            let quote = &prefix[prefix.len() - 1..];
            let body = &rest[prefix.len()..];
            let len = body.find(quote).unwrap_or(body.len());
            push(decode_entities(&body[..len]));
            i += prefix.len() + len;
        } else if rest.starts_with("http://") || rest.starts_with("https://") {
            let len = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
                .unwrap_or(rest.len());
            push(
                decode_entities(&rest[..len])
                    .trim_end_matches(['.', ',', ')', '>', ';'])
                    .to_string(),
            );
            i += len;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    urls
}

/// Requirement caps shared by every provider.
pub(crate) const MAX_LINKED: usize = 10;
pub(crate) const MAX_STORIES: usize = 3;
pub(crate) const MAX_FILES: usize = 3;
const MAX_FILE_CHARS: usize = 200_000;

/// A fetched requirement file as text: `None` when it is not UTF-8, cut at `MAX_FILE_CHARS`.
pub(crate) fn file_text(bytes: Vec<u8>) -> Option<String> {
    let mut text = String::from_utf8(bytes).ok()?;
    if let Some((cut, _)) = text.char_indices().nth(MAX_FILE_CHARS) {
        text.truncate(cut);
        text.push_str("\n[truncated]");
    }
    Some(text)
}

/// `%XX` decoding of a URL path segment; `None` when the result is not UTF-8.
pub(crate) fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = s
            .get(i + 1..i + 3)
            .filter(|h| bytes[i] == b'%' && h.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_keeps_structure() {
        assert_eq!(
            html_to_text(
                "<div>Rule&nbsp;A</div><ul><li>x &amp; y</li><li>z</li></ul><p>a<br>b</p>"
            ),
            "Rule A\n- x & y\n- z\na\nb"
        );
    }

    #[test]
    fn file_text_cuts_long_files_and_rejects_binary() {
        let long = "é".repeat(MAX_FILE_CHARS + 1);
        let cut = file_text(long.into_bytes()).unwrap_or_default();
        assert_eq!(cut.chars().count(), MAX_FILE_CHARS + "\n[truncated]".len());
        assert!(cut.ends_with("é\n[truncated]"));
        assert_eq!(file_text(b"short".to_vec()).as_deref(), Some("short"));
        assert_eq!(file_text(vec![0xff, 0xfe]), None);
    }

    #[test]
    fn percent_decode_handles_utf8_and_stray_percent() {
        assert_eq!(percent_decode("Caf%C3%A9%20v2").as_deref(), Some("Café v2"));
        assert_eq!(percent_decode("100%+1%").as_deref(), Some("100%+1%"));
        assert_eq!(percent_decode("%FF"), None);
    }

    #[test]
    fn extract_urls_reads_href_and_bare_links() {
        assert_eq!(
            extract_urls(
                r#"<a href="https://dev.azure.com/o/p/_git/r?path=/a.md">PRD</a> see https://x.test/b.md."#
            ),
            [
                "https://dev.azure.com/o/p/_git/r?path=/a.md",
                "https://x.test/b.md"
            ]
        );
        // Azure's editor stores a pasted link as `<a href="U">U</a>`, both `&amp;`-escaped.
        let link = "https://dev.azure.com/o/p/_git/r?path=/a.md&amp;version=GBmain";
        assert_eq!(
            extract_urls(&format!(r#"<a href="{link}">{link}</a>"#)),
            ["https://dev.azure.com/o/p/_git/r?path=/a.md&version=GBmain"]
        );
    }
}
