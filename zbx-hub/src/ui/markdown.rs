use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use regex::Regex;

use crate::types::TicketAttachment;
use crate::ui::theme;

const CODE_BG: Color = Color::Rgb(0x1b, 0x20, 0x2c);

/// Render Markdown (and common Jira wiki markup) into styled Ratatui lines
/// with no length limit and inline attachment badge resolution.
#[cfg(test)]
pub fn render_markdown(
    text: &str,
    base_style: Style,
    attachments: &[TicketAttachment],
) -> Vec<Line<'static>> {
    render_markdown_with_media(text, base_style, attachments)
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

/// Like [`render_markdown`], but also returns the indices of any resolved
/// attachments referenced on each line (for inline media rendering).
pub fn render_markdown_with_media(
    text: &str,
    base_style: Style,
    attachments: &[TicketAttachment],
) -> Vec<(Line<'static>, Vec<usize>)> {
    if text.is_empty() {
        return Vec::new();
    }

    static JIRA_HEADING_RE: OnceLock<Regex> = OnceLock::new();
    let jira_heading_re = JIRA_HEADING_RE
        .get_or_init(|| Regex::new(r"^h([1-6])\.\s+(.*)$").expect("jira heading regex"));

    static MD_HEADING_RE: OnceLock<Regex> = OnceLock::new();
    let md_heading_re = MD_HEADING_RE
        .get_or_init(|| Regex::new(r"^(#{1,6})\s+(.*)$").expect("md heading regex"));

    static ORDERED_LIST_RE: OnceLock<Regex> = OnceLock::new();
    let ordered_list_re = ORDERED_LIST_RE
        .get_or_init(|| Regex::new(r"^(\s*)(\d+[.)])\s+(.*)$").expect("ordered list regex"));

    static BULLET_LIST_RE: OnceLock<Regex> = OnceLock::new();
    let bullet_list_re = BULLET_LIST_RE
        .get_or_init(|| Regex::new(r"^(\s*)([-*+])\s+(.*)$").expect("bullet list regex"));

    static JIRA_BULLET_RE: OnceLock<Regex> = OnceLock::new();
    let jira_bullet_re = JIRA_BULLET_RE
        .get_or_init(|| Regex::new(r"^(\*{2,}|#{2,})\s+(.*)$").expect("jira bullet regex"));

    static TABLE_SEP_RE: OnceLock<Regex> = OnceLock::new();
    let table_sep_re = TABLE_SEP_RE
        .get_or_init(|| Regex::new(r"^\|[\s:|-]+\|?\s*$").expect("table sep regex"));

    static COLOR_TAG_RE: OnceLock<Regex> = OnceLock::new();
    let color_tag_re = COLOR_TAG_RE
        .get_or_init(|| Regex::new(r"\{color(?::[^}]*)?\}").expect("color tag regex"));

    let mut out: Vec<(Line<'static>, Vec<usize>)> = Vec::new();
    let mut in_code_block = false;
    let mut in_quote_block = false;

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    for raw_line in normalized.split('\n') {
        let trimmed = raw_line.trim();

        // Fenced code blocks: ```lang ... ```
        if let Some(rest) = trimmed.strip_prefix("```") {
            if !in_code_block {
                in_code_block = true;
                let lang = rest.trim();
                let header = if lang.is_empty() {
                    "┌─ code".to_string()
                } else {
                    format!("┌─ {lang}")
                };
                out.push((
                    Line::styled(header, Style::default().fg(theme::DIM).bg(CODE_BG)),
                    Vec::new(),
                ));
            } else {
                in_code_block = false;
                out.push((
                    Line::styled("└─".to_string(), Style::default().fg(theme::DIM).bg(CODE_BG)),
                    Vec::new(),
                ));
            }
            continue;
        }

        if in_code_block {
            out.push((
                Line::from(vec![
                    Span::styled("│ ", Style::default().fg(theme::DIM).bg(CODE_BG)),
                    Span::styled(
                        raw_line.to_string(),
                        Style::default().fg(theme::GREEN).bg(CODE_BG),
                    ),
                ]),
                Vec::new(),
            ));
            continue;
        }

        // Jira {quote} blocks
        if trimmed == "{quote}" {
            in_quote_block = !in_quote_block;
            continue;
        }

        let cleaned = color_tag_re.replace_all(raw_line, "");
        let line = cleaned.as_ref();
        let line_trimmed = line.trim();

        if line_trimmed.is_empty() {
            out.push((Line::raw(""), Vec::new()));
            continue;
        }

        let mut media_refs = Vec::new();

        // Blockquotes: > quote or bq. quote or inside {quote}
        if in_quote_block {
            let quote_style = base_style.fg(theme::MUTED).add_modifier(Modifier::ITALIC);
            let mut spans = vec![Span::styled("▍ ", Style::default().fg(theme::PURPLE))];
            spans.extend(parse_inline(line, quote_style, attachments, &mut media_refs));
            out.push((Line::from(spans), media_refs));
            continue;
        }
        if let Some(rest) = line_trimmed
            .strip_prefix("> ")
            .or_else(|| line_trimmed.strip_prefix("bq. "))
            .or_else(|| (line_trimmed == ">").then_some(""))
        {
            let quote_style = base_style.fg(theme::MUTED).add_modifier(Modifier::ITALIC);
            let mut spans = vec![Span::styled("▍ ", Style::default().fg(theme::PURPLE))];
            spans.extend(parse_inline(rest, quote_style, attachments, &mut media_refs));
            out.push((Line::from(spans), media_refs));
            continue;
        }

        // Horizontal rule
        if matches!(line_trimmed, "---" | "***" | "___" | "----") {
            out.push((
                Line::styled(
                    "────────────────────────────".to_string(),
                    Style::default().fg(theme::BORDER),
                ),
                Vec::new(),
            ));
            continue;
        }

        // Headings (Markdown #..###### or Jira h1. .. h6.)
        if let Some(caps) = md_heading_re.captures(line_trimmed) {
            let level = caps[1].len();
            let heading_text = &caps[2];
            out.push(render_heading(level, heading_text, attachments));
            continue;
        }
        if let Some(caps) = jira_heading_re.captures(line_trimmed) {
            let level: usize = caps[1].parse().unwrap_or(3);
            let heading_text = &caps[2];
            out.push(render_heading(level, heading_text, attachments));
            continue;
        }

        // Tables (Jira || hdr || and Markdown | cell |)
        if line_trimmed.starts_with("||") && line_trimmed.ends_with("||") && line_trimmed.len() >= 4 {
            let inner = &line_trimmed[2..line_trimmed.len() - 2];
            let cells: Vec<&str> = inner.split("||").map(str::trim).collect();
            let header_style = Style::default()
                .fg(theme::CYAN)
                .add_modifier(Modifier::BOLD);
            let mut spans = Vec::new();
            for (idx, cell) in cells.iter().enumerate() {
                if idx > 0 {
                    spans.push(Span::styled(" │ ", Style::default().fg(theme::BORDER)));
                }
                spans.extend(parse_inline(cell, header_style, attachments, &mut media_refs));
            }
            out.push((Line::from(spans), media_refs));
            continue;
        }
        if line_trimmed.starts_with('|') && line_trimmed.ends_with('|') && line_trimmed.len() >= 2 {
            if table_sep_re.is_match(line_trimmed) {
                out.push((
                    Line::styled(
                        "────────────────────────────".to_string(),
                        Style::default().fg(theme::BORDER),
                    ),
                    Vec::new(),
                ));
                continue;
            }
            let inner = &line_trimmed[1..line_trimmed.len() - 1];
            let cells: Vec<&str> = inner.split('|').map(str::trim).collect();
            let mut spans = Vec::new();
            for (idx, cell) in cells.iter().enumerate() {
                if idx > 0 {
                    spans.push(Span::styled(" │ ", Style::default().fg(theme::BORDER)));
                }
                spans.extend(parse_inline(cell, base_style, attachments, &mut media_refs));
            }
            out.push((Line::from(spans), media_refs));
            continue;
        }

        // Nested Jira lists: ** item, *** item, ## item
        if let Some(caps) = jira_bullet_re.captures(line_trimmed) {
            let marker = &caps[1];
            let depth = marker.len().saturating_sub(1);
            let indent = "  ".repeat(depth);
            let glyph = if marker.starts_with('#') { "· " } else { "◦ " };
            let mut spans = vec![Span::styled(
                format!("{indent}{glyph}"),
                Style::default().fg(theme::ACCENT),
            )];
            spans.extend(parse_inline(&caps[2], base_style, attachments, &mut media_refs));
            out.push((Line::from(spans), media_refs));
            continue;
        }

        // Ordered list: 1. item
        if let Some(caps) = ordered_list_re.captures(line) {
            let indent = &caps[1];
            let num = &caps[2];
            let mut spans = vec![Span::styled(
                format!("{indent}{num} "),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            )];
            spans.extend(parse_inline(&caps[3], base_style, attachments, &mut media_refs));
            out.push((Line::from(spans), media_refs));
            continue;
        }

        // Unordered bullet list: - item, * item, + item
        if let Some(caps) = bullet_list_re.captures(line) {
            let indent = &caps[1];
            let depth = indent.len() / 2;
            let glyph = if depth == 0 { "• " } else { "◦ " };
            let mut spans = vec![Span::styled(
                format!("{indent}{glyph}"),
                Style::default().fg(theme::ACCENT),
            )];
            spans.extend(parse_inline(&caps[3], base_style, attachments, &mut media_refs));
            out.push((Line::from(spans), media_refs));
            continue;
        }

        // Plain paragraph line
        let spans = parse_inline(line, base_style, attachments, &mut media_refs);
        out.push((Line::from(spans), media_refs));
    }

    if in_code_block {
        out.push((
            Line::styled("└─".to_string(), Style::default().fg(theme::DIM).bg(CODE_BG)),
            Vec::new(),
        ));
    }

    out
}

fn render_heading(
    level: usize,
    text: &str,
    attachments: &[TicketAttachment],
) -> (Line<'static>, Vec<usize>) {
    let color = match level {
        1 => theme::ACCENT,
        2 => theme::CYAN,
        3 => theme::PURPLE,
        _ => theme::TEXT,
    };
    let style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let mut media_refs = Vec::new();
    let spans = parse_inline(text, style, attachments, &mut media_refs);
    (Line::from(spans), media_refs)
}

fn find_attachment_badge(
    reference: &str,
    attachments: &[TicketAttachment],
    default_kind: &str,
) -> (Span<'static>, Option<usize>) {
    let base_name = reference
        .split('|')
        .next()
        .unwrap_or(reference)
        .trim();
    let lower_ref = base_name.to_lowercase();

    let found = attachments.iter().enumerate().find(|(_, a)| {
        let a_lower = a.filename.to_lowercase();
        a_lower == lower_ref || lower_ref.ends_with(&format!("/{a_lower}"))
    });

    match found {
        Some((idx, att)) => {
            let kind = att.kind_label();
            let color = match kind {
                "IMG" => theme::GREEN,
                "VID" | "AUD" => theme::ORANGE,
                "PDF" => theme::RED,
                _ => theme::CYAN,
            };
            (
                Span::styled(
                    format!("[{kind} {} #{}]", att.filename, idx + 1),
                    Style::default()
                        .fg(color)
                        .bg(CODE_BG)
                        .add_modifier(Modifier::BOLD),
                ),
                Some(idx),
            )
        }
        None => {
            let label = if base_name.is_empty() {
                reference.to_string()
            } else {
                base_name.to_string()
            };
            (
                Span::styled(
                    format!("[{default_kind} {label}]"),
                    Style::default().fg(theme::CYAN).bg(CODE_BG),
                ),
                None,
            )
        }
    }
}

fn push_plain(spans: &mut Vec<Span<'static>>, buf: &mut String, style: Style) {
    if !buf.is_empty() {
        spans.push(Span::styled(std::mem::take(buf), style));
    }
}

fn find_closing(s: &str, from: usize, needle: &str) -> Option<usize> {
    s[from..].find(needle).map(|off| from + off)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric()
}

fn parse_inline(
    input: &str,
    base_style: Style,
    attachments: &[TicketAttachment],
    media_refs: &mut Vec<usize>,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let mut i = 0usize;
    let len = input.len();

    while i < len {
        let rest = &input[i..];

        // Inline code: `...`
        if rest.starts_with('`') {
            if let Some(end) = find_closing(input, i + 1, "`") {
                if end > i + 1 {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.push(Span::styled(
                        input[i + 1..end].to_string(),
                        Style::default().fg(theme::GREEN).bg(CODE_BG),
                    ));
                    i = end + 1;
                    continue;
                }
            }
        }

        // Jira monospace: {{...}}
        if rest.starts_with("{{") {
            if let Some(end) = find_closing(input, i + 2, "}}") {
                if end > i + 2 {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.push(Span::styled(
                        input[i + 2..end].to_string(),
                        Style::default().fg(theme::GREEN).bg(CODE_BG),
                    ));
                    i = end + 2;
                    continue;
                }
            }
        }

        // Markdown image: ![alt](url)
        if rest.starts_with("![") {
            if let Some(alt_end) = find_closing(input, i + 2, "](") {
                if let Some(url_end) = find_closing(input, alt_end + 2, ")") {
                    let alt = &input[i + 2..alt_end];
                    let url = &input[alt_end + 2..url_end];
                    push_plain(&mut spans, &mut buf, base_style);
                    let display = if !alt.is_empty() { alt } else { url };
                    let (badge, found_idx) = find_attachment_badge(url, attachments, "IMG");
                    if let Some(idx) = found_idx {
                        media_refs.push(idx);
                        spans.push(badge);
                    } else {
                        let (alt_badge, alt_idx) = find_attachment_badge(display, attachments, "IMG");
                        if let Some(idx) = alt_idx {
                            media_refs.push(idx);
                        }
                        spans.push(alt_badge);
                    }
                    i = url_end + 1;
                    continue;
                }
            }
        }

        // Jira embedded media: !filename.png! or !filename.png|thumbnail!
        if rest.starts_with('!') && !rest.starts_with("! ") {
            if let Some(end) = find_closing(input, i + 1, "!") {
                let inner = &input[i + 1..end];
                if !inner.is_empty()
                    && !inner.contains('\n')
                    && !inner.starts_with(' ')
                    && !inner.ends_with(' ')
                    && inner.len() <= 200
                    && (inner.contains('.') || inner.contains('|'))
                {
                    push_plain(&mut spans, &mut buf, base_style);
                    let (badge, found_idx) = find_attachment_badge(inner, attachments, "IMG");
                    if let Some(idx) = found_idx {
                        media_refs.push(idx);
                    }
                    spans.push(badge);
                    i = end + 1;
                    continue;
                }
            }
        }

        // Jira mention: [~username]
        if rest.starts_with("[~") {
            if let Some(end) = find_closing(input, i + 2, "]") {
                let user = &input[i + 2..end];
                if !user.is_empty() && !user.contains(' ') {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.push(Span::styled(
                        format!("@{user}"),
                        base_style.fg(theme::PURPLE).add_modifier(Modifier::BOLD),
                    ));
                    i = end + 1;
                    continue;
                }
            }
        }

        // Jira file attachment: [^filename.ext]
        if rest.starts_with("[^") {
            if let Some(end) = find_closing(input, i + 2, "]") {
                let fname = &input[i + 2..end];
                if !fname.is_empty() && !fname.contains('\n') {
                    push_plain(&mut spans, &mut buf, base_style);
                    let (badge, found_idx) = find_attachment_badge(fname, attachments, "FILE");
                    if let Some(idx) = found_idx {
                        media_refs.push(idx);
                    }
                    spans.push(badge);
                    i = end + 1;
                    continue;
                }
            }
        }

        // Markdown link: [label](url)
        if rest.starts_with('[') {
            if let Some(label_end) = find_closing(input, i + 1, "](") {
                if let Some(url_end) = find_closing(input, label_end + 2, ")") {
                    let label = &input[i + 1..label_end];
                    if !label.is_empty() && !label.contains('\n') {
                        push_plain(&mut spans, &mut buf, base_style);
                        spans.push(Span::styled(
                            label.to_string(),
                            base_style.fg(theme::CYAN).add_modifier(Modifier::UNDERLINED),
                        ));
                        i = url_end + 1;
                        continue;
                    }
                }
            }
            // Jira link: [label|url]
            if let Some(end) = find_closing(input, i + 1, "]") {
                let inner = &input[i + 1..end];
                if let Some((label, url)) = inner.split_once('|') {
                    if !label.is_empty() && !url.is_empty() && !inner.contains('\n') {
                        push_plain(&mut spans, &mut buf, base_style);
                        spans.push(Span::styled(
                            label.to_string(),
                            base_style.fg(theme::CYAN).add_modifier(Modifier::UNDERLINED),
                        ));
                        i = end + 1;
                        continue;
                    }
                } else if inner.starts_with("http://") || inner.starts_with("https://") {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.push(Span::styled(
                        inner.to_string(),
                        base_style.fg(theme::CYAN).add_modifier(Modifier::UNDERLINED),
                    ));
                    i = end + 1;
                    continue;
                }
            }
        }

        // Bold: **text**
        if rest.starts_with("**") {
            if let Some(end) = find_closing(input, i + 2, "**") {
                if end > i + 2 {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.extend(parse_inline(
                        &input[i + 2..end],
                        base_style.add_modifier(Modifier::BOLD),
                        attachments,
                        media_refs,
                    ));
                    i = end + 2;
                    continue;
                }
            }
        }

        // Bold: __text__
        if rest.starts_with("__") {
            if let Some(end) = find_closing(input, i + 2, "__") {
                if end > i + 2 {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.extend(parse_inline(
                        &input[i + 2..end],
                        base_style.add_modifier(Modifier::BOLD),
                        attachments,
                        media_refs,
                    ));
                    i = end + 2;
                    continue;
                }
            }
        }

        // Strikethrough: ~~text~~
        if rest.starts_with("~~") {
            if let Some(end) = find_closing(input, i + 2, "~~") {
                if end > i + 2 {
                    push_plain(&mut spans, &mut buf, base_style);
                    spans.extend(parse_inline(
                        &input[i + 2..end],
                        base_style.add_modifier(Modifier::CROSSED_OUT),
                        attachments,
                        media_refs,
                    ));
                    i = end + 2;
                    continue;
                }
            }
        }

        // Single *text* (Markdown italic / Jira bold)
        if rest.starts_with('*') && !rest.starts_with("**") && !rest.starts_with("* ") {
            let prev_ok = i == 0 || !input[..i].chars().next_back().is_some_and(is_word_char);
            if prev_ok {
                if let Some(end) = find_closing(input, i + 1, "*") {
                    let inner = &input[i + 1..end];
                    let next_ok = end + 1 >= len
                        || !input[end + 1..].chars().next().is_some_and(is_word_char);
                    if !inner.is_empty()
                        && next_ok
                        && !inner.starts_with(' ')
                        && !inner.ends_with(' ')
                    {
                        push_plain(&mut spans, &mut buf, base_style);
                        spans.extend(parse_inline(
                            inner,
                            base_style.add_modifier(Modifier::ITALIC),
                            attachments,
                            media_refs,
                        ));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }

        // Single _text_ (italic, avoiding snake_case)
        if rest.starts_with('_') && !rest.starts_with("__") && !rest.starts_with("_ ") {
            let prev_ok = i == 0 || !input[..i].chars().next_back().is_some_and(is_word_char);
            if prev_ok {
                if let Some(end) = find_closing(input, i + 1, "_") {
                    let inner = &input[i + 1..end];
                    let next_ok = end + 1 >= len
                        || !input[end + 1..].chars().next().is_some_and(is_word_char);
                    if !inner.is_empty()
                        && next_ok
                        && !inner.starts_with(' ')
                        && !inner.ends_with(' ')
                    {
                        push_plain(&mut spans, &mut buf, base_style);
                        spans.extend(parse_inline(
                            inner,
                            base_style.add_modifier(Modifier::ITALIC),
                            attachments,
                            media_refs,
                        ));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }

        // Bare URL: http://... or https://...
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end_offset = rest
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | ','))
                .unwrap_or(rest.len());
            let mut url = &rest[..end_offset];
            while url.ends_with('.') || url.ends_with(';') {
                url = &url[..url.len() - 1];
            }
            if url.len() > 8 {
                push_plain(&mut spans, &mut buf, base_style);
                spans.push(Span::styled(
                    url.to_string(),
                    base_style.fg(theme::CYAN).add_modifier(Modifier::UNDERLINED),
                ));
                i += url.len();
                continue;
            }
        }

        let ch = rest.chars().next().expect("non-empty rest");
        buf.push(ch);
        i += ch.len_utf8();
    }

    push_plain(&mut spans, &mut buf, base_style);
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_text(line: &Line<'_>) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn sample_attachments() -> Vec<TicketAttachment> {
        vec![
            TicketAttachment {
                id: "1".to_string(),
                filename: "screenshot.png".to_string(),
                mime_type: "image/png".to_string(),
                size: 2048,
                content_url: "https://support.zabbix.com/secure/attachment/1/screenshot.png"
                    .to_string(),
                author: "Alice".to_string(),
                created: "2026-12-18T10:00:00.000+0200".to_string(),
                created_ms: 1_000,
            },
            TicketAttachment {
                id: "2".to_string(),
                filename: "debug.log".to_string(),
                mime_type: "text/plain".to_string(),
                size: 512,
                content_url: "https://support.zabbix.com/secure/attachment/2/debug.log".to_string(),
                author: "Bob".to_string(),
                created: "2026-12-18T10:05:00.000+0200".to_string(),
                created_ms: 2_000,
            },
        ]
    }

    #[test]
    fn renders_markdown_headings_lists_code_and_quotes() {
        let input = "\
# Main Title
h2. Sub Title

- first item
1. numbered item
> quoted line

```rust
let x = 1;
```";
        let lines = render_markdown(input, Style::default().fg(theme::TEXT), &[]);
        let texts: Vec<String> = lines.iter().map(line_text).collect();

        assert_eq!(texts[0], "Main Title");
        assert!(lines[0].spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(texts[1], "Sub Title");
        assert_eq!(texts[3], "• first item");
        assert_eq!(texts[4], "1. numbered item");
        assert_eq!(texts[5], "▍ quoted line");
        assert_eq!(texts[7], "┌─ rust");
        assert_eq!(texts[8], "│ let x = 1;");
        assert_eq!(texts[9], "└─");
    }

    #[test]
    fn resolves_jira_and_markdown_inline_formatting_and_media() {
        let attachments = sample_attachments();
        let input = "See **bold**, `code`, {{mono}}, [~ggrigorjevs], [link|https://example.com], !screenshot.png|thumbnail!, and [^debug.log].";
        let lines = render_markdown(input, Style::default().fg(theme::TEXT), &attachments);
        assert_eq!(lines.len(), 1);
        let full = line_text(&lines[0]);
        assert!(full.contains("bold"));
        assert!(full.contains("code"));
        assert!(full.contains("mono"));
        assert!(full.contains("@ggrigorjevs"));
        assert!(full.contains("link"));
        assert!(full.contains("[IMG screenshot.png #1]"));
        assert!(full.contains("[FILE debug.log #2]"));
    }

    #[test]
    fn preserves_snake_case_and_long_comments_without_truncation() {
        let long_body = format!("my_var_name {}", "word ".repeat(600));
        let lines = render_markdown(&long_body, Style::default().fg(theme::TEXT), &[]);
        let full = line_text(&lines[0]);
        assert!(full.contains("my_var_name"));
        assert_eq!(full.len(), long_body.len());
    }
}
