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
fn decode_entities(s: &str) -> String {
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

/// `href="…"` values (entity-decoded) and bare `http(s)://` URLs, in order, deduplicated.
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
                rest[..len]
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
    }
}
