//! Q-039 `rich_text_tiptap_markdown`: a stored TipTap JSON document rendered to Markdown.
//!
//! Ports, from `packages/twenty-shared/src/utils/tiptap/`: `tiptap-document-to-markdown.ts` ->
//! [`tip_tap_document_to_markdown`] (the rendering helpers are private functions of the same names in snake_case),
//! `parse-tiptap-json-document.ts` -> `parseTipTapJsonDocument` is [`crate::rich_text_field::parse_tiptap_json_document`]
//! (Q-042, already pinned by its own golden rows and replayed again here) and `parseCanonicalTipTapJsonDocument` ->
//! [`parse_canonical_tiptap_json_document`]; the type tables (`tiptap-node-types.ts`, `tiptap-mark-types.ts`,
//! `tiptap-marks-render-order.ts`, `tiptap-document-schema-version.ts` = 1) are the constants below;
//! `formatRecordReference` / `formatSkillReference` (`twenty-shared/src/ai/utils/`) are the two `format!` calls.
//!
//! The renderer works on the serde `Value` of a document. A SERIALISED document is validated by
//! `parseTipTapJsonDocument` first (anything else is returned as it is); a document OBJECT is not validated
//! upstream either, so [`TipTapDocumentInput::Document`] must hold a structurally valid tree (string `type`, object
//! `attrs`, string `text`, array `content` of nodes, array `marks` of marks with a string `type`): other shapes make
//! upstream throw a TypeError and are not covered. [`TipTapMarkdown`] implements the
//! [`crate::rich_text_field::TipTapMarkdownRenderer`] trait that Q-042 takes.
//!
//! # Regexes of the renderer, each translated by hand (`.` / `\s` / `^` / `$` differ in the `regex` crate)
//!
//! - `escapeMarkdownText`: `/([\\`*_[\]{}<>~|#&])/g` -> `\$1` is a per-character escape;
//!   `/^(\s{0,3})>(?=\s|$)/gm` -> `$1\>`, `/^(\s{0,3})-(?=-{2}|\s|$)/gm` -> `$1\-`, `/^(\s{0,3})\+(?=\s|$)/gm` ->
//!   `$1\+`, `/^(\s{0,3}\d+)([.)])(?=\s|$)/gm` -> `$1\$2` are [`escape_line_start`]: `^` with the `m` flag is the start of
//!   the text or the position after a line terminator (`\n`, `\r`, U+2028, U+2029), `\s` is [`js_is_whitespace`] (it
//!   includes the line terminators, so `\s{0,3}` can span lines), the greedy `\s{0,3}` backs off only when the next
//!   character cannot match the marker (a run of four whitespace characters never matches), `$` is the end of the text
//!   or a line terminator, `\d` is `[0-9]`.
//! - `escapeMarkdownDestination`: `/[\\()<>\s]/g` -> a fixed `%XX` for `\ ( ) < >`, `encodeURIComponent` (UTF-8
//!   percent-encoding in upper-case hex) for each `\s` character.
//! - `buildBacktickFence`: `/`+/g` -> runs of backticks counted by hand.
//! - `.replace(/\n+/g, ' ')` in table cells: runs of `\n` become one space.
//!
//! Library behaviour: none (no library); JS built-ins: `String.prototype.trim` ([`crate::js::js_trim`]), `split('\n')`,
//! `repeat`, `Array.prototype.sort` (stable) with `indexOf` of the render order (unknown marks, `-1`, sort first),
//! `Math.min` / `Math.max`, the JS text of a number ([`crate::js::js_number_to_string`]) for list numbers.
//!
//! Replayed: `tiptap-markdown.json` (upstream's real functions). Not covered: documents that are not structurally
//! valid objects (see above), JSON numbers beyond the double range in a serialised document, lone surrogates.

use crate::js::{js_is_whitespace, js_number_to_string, js_trim};
use crate::rich_text_field::{
    parse_tiptap_json_document, TipTapDocumentInput, TipTapMarkdownRenderer,
};
use serde_json::{Map, Value};

/// `TIPTAP_DOCUMENT_SCHEMA_VERSION`.
pub const TIPTAP_DOCUMENT_SCHEMA_VERSION: f64 = 1.0;

/// `TIPTAP_MARKS_RENDER_ORDER`.
const MARKS_RENDER_ORDER: [&str; 5] = ["underline", "bold", "italic", "strike", "link"];

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The `m`-flag lookahead `(?=\s|$)` at `at`: end of the text or a whitespace character.
fn followed_by_whitespace_or_end(chars: &[char], at: usize) -> bool {
    chars.get(at).is_none_or(|c| js_is_whitespace(*c))
}

/// One of the four line-start escapes: at every line start try `\s{0,3}` + `prefix_after_whitespace` + marker +
/// lookahead; on a match the marker gets a backslash. `marker_end` returns, for the text at `from` (after the
/// whitespace), the length of the prefix that stays in group 1 (digits) and the marker position, or `None`.
fn escape_line_start(
    text: &str,
    marker_at: impl Fn(&[char], usize) -> Option<usize>,
    lookahead_ok: impl Fn(&[char], usize) -> bool,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let at_line_start = i == 0 || is_line_terminator(chars[i - 1]);
        if at_line_start {
            // greedy \s{0,3}: exactly min(run, 3) characters (a shorter whitespace prefix would need a whitespace
            // character to be the marker, which none is)
            let run = chars[i..]
                .iter()
                .take(3)
                .take_while(|c| js_is_whitespace(**c))
                .count();
            if let Some(marker) = marker_at(&chars, i + run) {
                if lookahead_ok(&chars, marker + 1) {
                    out.extend(&chars[i..marker]);
                    out.push('\\');
                    out.push(chars[marker]);
                    i = marker + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `escapeMarkdownText`.
fn escape_markdown_text(text: &str) -> String {
    // .replace(/([\\`*_[\]{}<>~|#&])/g, '\\$1')
    let mut escaped = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '{' | '}' | '<' | '>' | '~' | '|' | '#' | '&'
        ) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    // .replace(/^(\s{0,3})>(?=\s|$)/gm, '$1\\>')
    let escaped = escape_line_start(
        &escaped,
        |chars, at| (chars.get(at) == Some(&'>')).then_some(at),
        followed_by_whitespace_or_end,
    );
    // .replace(/^(\s{0,3})-(?=-{2}|\s|$)/gm, '$1\\-')
    let escaped = escape_line_start(
        &escaped,
        |chars, at| (chars.get(at) == Some(&'-')).then_some(at),
        |chars, at| {
            (chars.get(at) == Some(&'-') && chars.get(at + 1) == Some(&'-'))
                || followed_by_whitespace_or_end(chars, at)
        },
    );
    // .replace(/^(\s{0,3})\+(?=\s|$)/gm, '$1\\+')
    let escaped = escape_line_start(
        &escaped,
        |chars, at| (chars.get(at) == Some(&'+')).then_some(at),
        followed_by_whitespace_or_end,
    );
    // .replace(/^(\s{0,3}\d+)([.)])(?=\s|$)/gm, '$1\\$2')
    escape_line_start(
        &escaped,
        |chars, at| {
            let digits = chars[at.min(chars.len())..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits == 0 {
                return None;
            }
            matches!(chars.get(at + digits), Some('.') | Some(')')).then_some(at + digits)
        },
        followed_by_whitespace_or_end,
    )
}

/// `escapeMarkdownDestination`.
fn escape_markdown_destination(destination: &str) -> String {
    let mut out = String::with_capacity(destination.len() + 8);
    for c in destination.chars() {
        match c {
            '\\' => out.push_str("%5C"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            c if js_is_whitespace(c) => {
                // encodeURIComponent: UTF-8 bytes, upper-case hex
                let mut buffer = [0u8; 4];
                for byte in c.encode_utf8(&mut buffer).bytes() {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

// ---- node access ----------------------------------------------------------------------------------------------------

fn node_type(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn attrs(node: &Value) -> Option<&Map<String, Value>> {
    node.get("attrs").and_then(Value::as_object)
}

fn attr_str<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    attrs(node)?.get(key)?.as_str()
}

fn attr_number(node: &Value, key: &str) -> Option<f64> {
    attrs(node)?.get(key)?.as_f64()
}

fn content(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn marks(node: &Value) -> &[Value] {
    node.get("marks")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn text_of(node: &Value) -> &str {
    node.get("text").and_then(Value::as_str).unwrap_or_default()
}

fn render_children(node: &Value) -> String {
    content(node).iter().map(render_node).collect()
}

fn apply_mark(text: String, mark: &Value) -> String {
    match node_type(mark) {
        "bold" => format!("**{text}**"),
        "italic" => format!("_{text}_"),
        "underline" => format!("<u>{text}</u>"),
        "strike" => format!("~~{text}~~"),
        "link" => match attr_str(mark, "href") {
            Some(href) => format!("[{text}]({})", escape_markdown_destination(href)),
            None => text,
        },
        _ => text,
    }
}

/// `buildBacktickFence`: `` ` `` repeated `max(minimumLength, longest run + 1)` times.
fn build_backtick_fence(code: &str, minimum_length: usize) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for c in code.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run + 1);
        } else {
            run = 0;
        }
    }
    "`".repeat(minimum_length.max(longest))
}

fn render_inline_code(code: &str) -> String {
    let fence = build_backtick_fence(code, 1);
    let padding = if code.starts_with('`') || code.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{padding}{code}{padding}{fence}")
}

fn render_code_block(node: &Value) -> String {
    let code: String = content(node).iter().map(text_of).collect();
    let fence = build_backtick_fence(&code, 3);
    let language = attr_str(node, "language").unwrap_or_default();
    format!("{fence}{language}\n{code}\n{fence}\n\n")
}

/// `.replace(/\n+/g, ' ')`.
fn collapse_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        if c == '\n' {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            in_run = false;
            out.push(c);
        }
    }
    out
}

fn render_table_row(row: &Value) -> String {
    let cells: Vec<String> = content(row)
        .iter()
        .map(|cell| collapse_newlines(js_trim(&render_children(cell))))
        .collect();
    format!("| {} |", cells.join(" | "))
}

fn render_table(node: &Value) -> String {
    let rows = content(node);
    let Some((header_row, body_rows)) = rows.split_first() else {
        return String::new();
    };
    let separator = format!(
        "| {} |",
        content(header_row)
            .iter()
            .map(|_| "---")
            .collect::<Vec<_>>()
            .join(" | ")
    );
    let mut lines = vec![render_table_row(header_row), separator];
    lines.extend(body_rows.iter().map(render_table_row));
    format!("{}\n\n", lines.join("\n"))
}

fn render_mention(node: &Value) -> String {
    let object_name = attr_str(node, "objectNameSingular");
    let record_id = attr_str(node, "recordId");
    let label = attr_str(node, "label");
    if let (Some(object_name), Some(record_id)) = (object_name, record_id) {
        // formatRecordReference
        return format!(
            "[[record:{object_name}:{record_id}:{}]]",
            label.unwrap_or_default()
        );
    }
    match label {
        Some(label) => format!("@{label}"),
        None => String::new(),
    }
}

fn render_skill_tag(node: &Value) -> String {
    let skill_id = attr_str(node, "skillId");
    let label = attr_str(node, "label");
    if let (Some(skill_id), Some(label)) = (skill_id, label) {
        // formatSkillReference
        return format!("[[skill:{skill_id}:{label}]]");
    }
    label.unwrap_or_default().to_string()
}

fn render_list_item(item: &Value, marker: &str, checkbox: &str) -> String {
    let rendered = render_children(item);
    let mut lines = js_trim(&rendered).split('\n');
    let first_line = lines.next().unwrap_or_default();
    let indentation = " ".repeat(marker.encode_utf16().count());
    let indented_continuation = lines
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{indentation}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let tail = if indented_continuation.is_empty() {
        String::new()
    } else {
        format!("\n{indented_continuation}")
    };
    format!("{marker}{checkbox}{first_line}{tail}\n")
}

fn render_text(node: &Value) -> String {
    let node_marks = marks(node);
    if node_marks.iter().any(|mark| node_type(mark) == "code") {
        return render_inline_code(text_of(node));
    }
    let mut sorted: Vec<&Value> = node_marks.iter().collect();
    // sort((a, b) => order.indexOf(a.type) - order.indexOf(b.type)): stable, unknown types (-1) first
    sorted.sort_by_key(|mark| {
        MARKS_RENDER_ORDER
            .iter()
            .position(|known| *known == node_type(mark))
            .map_or(-1, |index| index as i32)
    });
    sorted
        .into_iter()
        .fold(escape_markdown_text(text_of(node)), |text, mark| {
            apply_mark(text, mark)
        })
}

fn render_node(node: &Value) -> String {
    match node_type(node) {
        "text" => render_text(node),
        "hardBreak" => "  \n".to_string(),
        "variableTag" => attr_str(node, "variable").unwrap_or_default().to_string(),
        "mentionTag" => render_mention(node),
        "skillTag" => render_skill_tag(node),
        "heading" => {
            let level = attr_number(node, "level").unwrap_or(1.0);
            // '#'.repeat(Math.min(Math.max(level, 1), 6)): repeat truncates a fractional count
            let count = level.clamp(1.0, 6.0).trunc() as usize;
            format!("{} {}\n\n", "#".repeat(count), render_children(node))
        }
        "paragraph" => format!("{}\n\n", render_children(node)),
        "bulletList" => {
            let items: String = content(node)
                .iter()
                .map(|item| render_list_item(item, "- ", ""))
                .collect();
            format!("{items}\n")
        }
        "taskList" => {
            let items: String = content(node)
                .iter()
                .map(|item| {
                    let checked =
                        attrs(item).and_then(|a| a.get("checked")) == Some(&Value::Bool(true));
                    render_list_item(item, "- ", if checked { "[x] " } else { "[ ] " })
                })
                .collect();
            format!("{items}\n")
        }
        "orderedList" => {
            let start = attr_number(node, "start").unwrap_or(1.0);
            let items: String = content(node)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    render_list_item(
                        item,
                        &format!("{}. ", js_number_to_string(start + index as f64)),
                        "",
                    )
                })
                .collect();
            format!("{items}\n")
        }
        "blockquote" => {
            let rendered = render_children(node);
            let quoted: Vec<String> = js_trim(&rendered)
                .split('\n')
                .map(|line| {
                    if line.is_empty() {
                        ">".to_string()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect();
            format!("{}\n\n", quoted.join("\n"))
        }
        "image" => {
            let alt = attr_str(node, "alt").unwrap_or_default();
            let src = attr_str(node, "src").unwrap_or_default();
            if src.is_empty() {
                escape_markdown_text(alt)
            } else {
                format!(
                    "![{}]({})\n\n",
                    escape_markdown_text(alt),
                    escape_markdown_destination(src)
                )
            }
        }
        "button" => {
            let label = render_children(node);
            match attr_str(node, "href") {
                Some(href) => format!("[{label}]({})\n\n", escape_markdown_destination(href)),
                None => format!("{label}\n\n"),
            }
        }
        "html" => attr_str(node, "html").unwrap_or_default().to_string(),
        "divider" => "---\n\n".to_string(),
        "codeBlock" => render_code_block(node),
        "table" => render_table(node),
        "file" => {
            let name = attr_str(node, "name").unwrap_or_default();
            let url = attr_str(node, "url").unwrap_or_default();
            if url.is_empty() {
                String::new()
            } else {
                format!(
                    "[{}]({})\n\n",
                    escape_markdown_text(if name.is_empty() { url } else { name }),
                    escape_markdown_destination(url)
                )
            }
        }
        _ => render_children(node),
    }
}

/// `tipTapDocumentToMarkdown`: a serialised document is parsed (`parseTipTapJsonDocument`; when that gives
/// nothing the string itself comes back, legacy Markdown), a document object is rendered as it is; the result is
/// trimmed.
pub fn tip_tap_document_to_markdown(document: TipTapDocumentInput<'_>) -> String {
    let parsed;
    let tree = match document {
        TipTapDocumentInput::Serialized(text) => match parse_tiptap_json_document(text) {
            Some(value) => {
                parsed = value;
                &parsed
            }
            None => return text.to_string(),
        },
        TipTapDocumentInput::Document(value) => value,
    };
    js_trim(&render_node(tree)).to_string()
}

/// `parseCanonicalTipTapJsonDocument`: the parsed document when its `attrs.schemaVersion` is exactly the current
/// version (`=== 1`: a number, not the string `'1'`), else `None`.
pub fn parse_canonical_tiptap_json_document(serialized_document: &str) -> Option<Value> {
    let document = parse_tiptap_json_document(serialized_document)?;
    let version = document.get("attrs")?.get("schemaVersion")?.as_f64()?;
    (version == TIPTAP_DOCUMENT_SCHEMA_VERSION).then_some(document)
}

/// The renderer Q-042 takes behind [`TipTapMarkdownRenderer`].
pub struct TipTapMarkdown;

impl TipTapMarkdownRenderer for TipTapMarkdown {
    fn tiptap_document_to_markdown(&self, document: TipTapDocumentInput<'_>) -> String {
        tip_tap_document_to_markdown(document)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec_document() -> Value {
        json!({
            "type": "doc",
            "attrs": {"schemaVersion": 1},
            "content": [
                {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Overview"}]},
                {"type": "paragraph", "content": [
                    {"type": "text", "text": "Hello "},
                    {"type": "text", "text": "Ada", "marks": [
                        {"type": "bold"},
                        {"type": "link", "attrs": {"href": "https://example.com"}}
                    ]},
                    {"type": "text", "text": " "},
                    {"type": "mentionTag", "attrs": {
                        "objectNameSingular": "person", "recordId": "person-id", "label": "Ada Lovelace"
                    }}
                ]},
                {"type": "bulletList", "content": [
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "First"}]}]},
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Second"}]}]}
                ]}
            ]
        })
    }

    fn render(document: &Value) -> String {
        tip_tap_document_to_markdown(TipTapDocumentInput::Document(document))
    }

    // ---- tiptap-document.test.ts: 10 `it` / 12 `expect` ------------------------------------------------------------

    #[test]
    fn parses_a_structurally_valid_document_without_filtering_extensions() {
        let document = spec_document();
        let parsed = parse_tiptap_json_document(&document.to_string());
        assert!(crate::golden::tagged_eq(&parsed.unwrap(), &document));
    }

    #[test]
    fn parses_only_documents_with_the_current_canonical_schema_version() {
        let document = spec_document();
        let parsed = parse_canonical_tiptap_json_document(&document.to_string());
        assert!(crate::golden::tagged_eq(&parsed.unwrap(), &document));
        assert!(parse_canonical_tiptap_json_document(
            &json!({"type": "doc", "content": []}).to_string()
        )
        .is_none());
        assert!(parse_canonical_tiptap_json_document(
            &json!({"type": "doc", "attrs": {"schemaVersion": 2}, "content": []}).to_string()
        )
        .is_none());
    }

    #[test]
    fn rejects_malformed_nested_nodes_and_marks() {
        let malformed = json!({
            "type": "doc",
            "content": [{"type": "paragraph", "content": [{"type": "text", "marks": [{"attrs": {}}]}]}]
        });
        assert!(parse_tiptap_json_document(&malformed.to_string()).is_none());
    }

    #[test]
    fn projects_canonical_documents_to_markdown_at_text_boundaries() {
        assert_eq!(
            render(&spec_document()),
            [
                "## Overview",
                "",
                "Hello [**Ada**](https://example.com) [[record:person:person-id:Ada Lovelace]]",
                "",
                "- First",
                "- Second"
            ]
            .join("\n")
        );
    }

    #[test]
    fn projects_blockquotes_to_markdown_quotes() {
        let document = json!({
            "type": "doc",
            "attrs": {"schemaVersion": 1},
            "content": [
                {"type": "blockquote", "content": [
                    {"type": "paragraph", "content": [{"type": "text", "text": "First"}]},
                    {"type": "paragraph", "content": [{"type": "text", "text": "Second"}]}
                ]},
                {"type": "paragraph", "content": [{"type": "text", "text": "After"}]}
            ]
        });
        assert_eq!(
            render(&document),
            ["> First", ">", "> Second", "", "After"].join("\n")
        );
    }

    #[test]
    fn projects_skill_tags_to_skill_references_in_markdown() {
        let document = json!({
            "type": "doc",
            "content": [{"type": "paragraph", "content": [
                {"type": "text", "text": "Use "},
                {"type": "skillTag", "attrs": {
                    "skillId": "skill-id", "name": "workflow-building", "label": "Workflow building"
                }}
            ]}]
        });
        assert_eq!(
            render(&document),
            "Use [[skill:skill-id:Workflow building]]"
        );
    }

    #[test]
    fn preserves_nested_list_hierarchy_in_markdown_projections() {
        let document = json!({
            "type": "doc",
            "content": [{"type": "bulletList", "content": [{"type": "listItem", "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "Parent"}]},
                {"type": "orderedList", "attrs": {"start": 3}, "content": [
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Child"}]}]}
                ]}
            ]}]}]
        });
        assert_eq!(render(&document), ["- Parent", "", "  3. Child"].join("\n"));
    }

    #[test]
    fn indents_nested_task_item_content_to_the_task_content_column() {
        let p =
            |text: &str| json!({"type": "paragraph", "content": [{"type": "text", "text": text}]});
        let li = |text: &str| json!({"type": "listItem", "content": [p(text)]});
        let document = json!({
            "type": "doc",
            "content": [{"type": "taskList", "content": [
                {"type": "taskItem", "attrs": {"checked": true}, "content": [
                    p("Done top"),
                    {"type": "taskList", "content": [
                        {"type": "taskItem", "attrs": {"checked": false}, "content": [p("Open child")]}
                    ]}
                ]},
                {"type": "taskItem", "attrs": {"checked": false}, "content": [
                    p("Plan launch"),
                    {"type": "bulletList", "content": [li("Draft email"), li("Book room")]}
                ]},
                {"type": "taskItem", "attrs": {"checked": false}, "content": [
                    p("Call Ada"), p("Ask about the renewal")
                ]}
            ]}]
        });
        assert_eq!(
            render(&document),
            [
                "- [x] Done top",
                "",
                "  - [ ] Open child",
                "- [ ] Plan launch",
                "",
                "  - Draft email",
                "  - Book room",
                "- [ ] Call Ada",
                "",
                "  Ask about the renewal"
            ]
            .join("\n")
        );
    }

    #[test]
    fn escapes_literal_markdown_text_and_link_destinations() {
        let document = json!({
            "type": "doc",
            "content": [
                {"type": "paragraph", "content": [
                    {"type": "text", "text": "1. Literal *stars* [brackets] "},
                    {"type": "text", "text": "linked", "marks": [
                        {"type": "link", "attrs": {"href": "https://example.com/a_(b c)"}}
                    ]}
                ]},
                {"type": "image", "attrs": {"alt": "[diagram]", "src": "https://example.com/a(b c).png"}}
            ]
        });
        assert_eq!(
            render(&document),
            [
                "1\\. Literal \\*stars\\* \\[brackets\\] [linked](https://example.com/a_%28b%20c%29)",
                "",
                "![\\[diagram\\]](https://example.com/a%28b%20c%29.png)"
            ]
            .join("\n")
        );
    }

    #[test]
    fn passes_legacy_text_through_unchanged() {
        assert_eq!(
            tip_tap_document_to_markdown(TipTapDocumentInput::Serialized("Legacy **Markdown**")),
            "Legacy **Markdown**"
        );
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn line_start_escapes_follow_the_m_flag_regexes() {
        assert_eq!(escape_markdown_text("- a"), "\\- a");
        assert_eq!(escape_markdown_text("a\n- b"), "a\n\\- b");
        assert_eq!(escape_markdown_text("---"), "\\---");
        assert_eq!(escape_markdown_text("-x"), "-x");
        assert_eq!(escape_markdown_text("    - four"), "    - four");
        assert_eq!(escape_markdown_text("   - three"), "   \\- three");
        assert_eq!(escape_markdown_text("1. a"), "1\\. a");
        assert_eq!(escape_markdown_text("12) a"), "12\\) a");
        assert_eq!(escape_markdown_text("1.a"), "1.a");
        assert_eq!(escape_markdown_text("a\r- b"), "a\r\\- b");
        assert_eq!(escape_markdown_text("a\u{2028}+ b"), "a\u{2028}\\+ b");
        assert_eq!(escape_markdown_text("> q"), "\\> q");
        assert_eq!(escape_markdown_text(""), "");
    }

    #[test]
    fn fences_and_destinations() {
        assert_eq!(build_backtick_fence("a``b```c", 3), "````");
        assert_eq!(build_backtick_fence("", 1), "`");
        assert_eq!(render_inline_code("`a"), "`` `a ``");
        assert_eq!(escape_markdown_destination("a b\u{a0}"), "a%20b%C2%A0");
        assert_eq!(collapse_newlines("a\n\nb\nc"), "a b c");
    }

    #[test]
    fn short_and_odd_inputs_do_not_panic() {
        assert_eq!(render(&json!({"type": "doc"})), "");
        assert_eq!(render(&json!({"type": "table"})), "");
        assert_eq!(
            render(&json!({"type": "table", "content": [{"type": "tableRow"}]})),
            "|  |
|  |"
        );
        assert_eq!(
            tip_tap_document_to_markdown(TipTapDocumentInput::Serialized("")),
            ""
        );
    }

    /// The golden test: every row of tiptap-markdown.json.
    #[test]
    fn golden_tiptap_markdown() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/tiptap-markdown.json"
        ));
        let stats = golden::replay("tiptap-markdown", &golden, |row| {
            let input = &row.input;
            let output = match row.function.as_deref().unwrap_or_default() {
                "tipTapDocumentToMarkdown" => {
                    let document = &input["document"];
                    Value::String(match document {
                        Value::String(text) => {
                            tip_tap_document_to_markdown(TipTapDocumentInput::Serialized(text))
                        }
                        other => tip_tap_document_to_markdown(TipTapDocumentInput::Document(other)),
                    })
                }
                "parseTipTapJsonDocument" => {
                    parse_tiptap_json_document(input["serialized"].as_str().unwrap_or_default())
                        .unwrap_or_else(golden::undefined)
                }
                "parseCanonicalTipTapJsonDocument" => parse_canonical_tiptap_json_document(
                    input["serialized"].as_str().unwrap_or_default(),
                )
                .unwrap_or_else(golden::undefined),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        // the optional rows: a `-0` in a parsed document (JSON.parse keeps the sign, serde_json cannot): counted
        let optional = stats.optional_replayed + stats.optional_skipped;
        assert_eq!(stats.replayed + optional, 824);
        // (parseCanonical on the same text answers undefined either way: only parseTipTapJsonDocument differs)
        assert_eq!(optional, 2);
        assert_eq!(stats.optional_mismatched, 1);
        assert_eq!(stats.not_expressible, 0);
    }
}
