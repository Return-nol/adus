//! Small text helpers shared by prompts, logs and posted comments.

use std::borrow::Cow;

/// Appended to a tool output cut after a context overflow.
pub(crate) const TRUNCATED_MARKER: &str = "\n[output truncated]";

/// Bungkus data tak tepercaya dalam `<tag>...</tag>`. Tag penutup yang sama di dalam data
/// dinetralkan supaya isi tidak bisa "keluar" dari bagiannya.
pub(crate) fn wrap(tag: &str, content: &str) -> String {
    format!("<{tag}>\n{}\n</{tag}>", neutralize_close_tag(content, tag))
}

/// Ganti `</` menjadi `<\/` bila diikuti (spasi opsional dan) nama `tag`, tanpa peduli huruf
/// besar/kecil: `</patch>`, `</PATCH>`, `</ patch>`, `</patch >` semuanya dinetralkan.
fn neutralize_close_tag(content: &str, tag: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(i) = rest.find("</") {
        let after = rest[i + 2..].trim_start();
        let closes = after
            .get(..tag.len())
            .is_some_and(|name| name.eq_ignore_ascii_case(tag));
        out.push_str(&rest[..i]);
        out.push_str(if closes { "<\\/" } else { "</" });
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn or_none(text: String) -> String {
    if text.is_empty() {
        "(none)".to_string()
    } else {
        text
    }
}

/// `text` cut to at most `max` chars, with `marker` appended when cut.
pub(crate) fn truncate_with_marker<'a>(text: &'a str, max: usize, marker: &str) -> Cow<'a, str> {
    match text.char_indices().nth(max) {
        Some((cut, _)) => Cow::Owned(format!("{}{marker}", &text[..cut])),
        None => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_tag_escape_is_case_and_space_insensitive() {
        let wrapped = wrap(
            "patch",
            "a</PATCH>b</ patch>c</patch >d</patchx>e</pr_title>f",
        );
        assert_eq!(
            wrapped,
            "<patch>\na<\\/PATCH>b<\\/ patch>c<\\/patch >d<\\/patchx>e</pr_title>f\n</patch>"
        );
        assert_eq!(neutralize_close_tag("x</", "patch"), "x</");
        assert_eq!(neutralize_close_tag("</é", "patch"), "</é");
    }

    #[test]
    fn truncate_with_marker_counts_chars_and_cuts_only_longer_text() {
        assert_eq!(truncate_with_marker("ééééé", 4, "…"), "éééé…");
        assert_eq!(truncate_with_marker("éééé", 4, "…"), "éééé");
    }
}
