//! Q-041 `rich_text_markdown_import`: Markdown text to the TipTap-shaped rich text document.
//!
//! Ports (under `packages/twenty-server/src/engine/core-modules/record-transformer/`):
//!
//! - `utils/convert-markdown-to-rich-text-document.util.ts` (`convertMarkdownToRichTextDocument` ->
//!   [`convert_markdown_to_rich_text_document`], private helpers under their snake_case names)
//! - `utils/convert-markdown-inline-tokens.util.ts` (`convertMarkdownInlineTokens` ->
//!   [`convert_markdown_inline_tokens`], `getChildTokens`, `isImageToken`, `splitAroundImages`)
//! - `constants/html-line-break-tag-pattern.constant.ts` -> [`is_html_line_break_tag`]
//! - `constants/spaces-and-tabs-only-pattern.constant.ts` -> [`is_spaces_and_tabs_only`]
//!
//! # Libraries behind traits
//!
//! - `marked` (17.0.1): `new Lexer({ gfm: true }).lex(markdown)` is [`MarkdownLexer::lex`]. Tokens are marked's
//!   token objects as JSON (`type`, `raw`, `text`, `tokens`, `items`, `depth`, `ordered`, `start`, `task`,
//!   `checked`, `lang`, `header`, `rows`, `align`, `href`, `escaped`, ...); a property that is `undefined` in JS is
//!   absent. The converter reads only those members, as upstream does. The crate has no Markdown lexer; the tests
//!   use the tokens the real lexer produced (`tail-rich-text-markdown.json`).
//! - `entities` (4.5.0): `decodeHTMLStrict(text)` is [`HtmlEntityDecoder::decode_html_strict`]; the tests answer
//!   from `tail-html-entities.json` (the real function on entity classes and on every text the corpus feeds it).
//! - `isSafeUrl` (inside `isStorableRichTextUrl`) is [`SafeUrl`], as in Q-040.

use crate::js::{js_number, js_truthy};
use crate::rich_text_support::{
    convert_text_to_tiptap_nodes, is_js_whitespace, is_storable_rich_text_url, js_number_value,
    js_trim_end, mark_of_type, node_of_type, SafeUrl, MARK_BOLD, MARK_CODE, MARK_ITALIC, MARK_LINK,
    MARK_STRIKE, NODE_BLOCKQUOTE, NODE_BULLET_LIST, NODE_CODE_BLOCK, NODE_DIVIDER, NODE_DOCUMENT,
    NODE_HARD_BREAK, NODE_HEADING, NODE_IMAGE, NODE_LIST_ITEM, NODE_ORDERED_LIST, NODE_PARAGRAPH,
    NODE_TABLE, NODE_TABLE_CELL, NODE_TABLE_HEADER, NODE_TABLE_ROW, NODE_TASK_ITEM, NODE_TASK_LIST,
    NODE_TEXT, RICH_TEXT_MAX_HEADING_LEVEL, TIPTAP_DOCUMENT_SCHEMA_VERSION,
};
use serde_json::{json, Map, Value};
use std::fmt;

/// The error of a [`MarkdownLexer`] (marked throws e.g. `Infinite loop on byte: <n>`; upstream does not catch it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownLexError(pub String);

impl fmt::Display for MarkdownLexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MarkdownLexError {}

/// `new Lexer({ gfm: true }).lex(markdown)` of marked 17.0.1: the block token list, as JSON.
pub trait MarkdownLexer {
    fn lex(&self, markdown: &str) -> Result<Vec<Value>, MarkdownLexError>;
}

/// `decodeHTMLStrict(text)` of entities 4.5.0.
pub trait HtmlEntityDecoder {
    fn decode_html_strict(&self, text: &str) -> String;
}

/// The libraries the converter calls.
#[derive(Clone, Copy)]
pub struct MarkdownImportLibraries<'a> {
    pub lexer: &'a dyn MarkdownLexer,
    pub entities: &'a dyn HtmlEntityDecoder,
    pub urls: &'a dyn SafeUrl,
}

// ---------------------------------------------------------------------------------------------------------------
// constants
// ---------------------------------------------------------------------------------------------------------------

/// `HTML_LINE_BREAK_TAG_PATTERN = /^<br\s*\/?>$/i`, written as a scanner: `<`, `b`/`B`, `r`/`R` (JS `/i` without
/// the `u` flag folds by `toUpperCase` and never maps a non-ASCII character to an ASCII one, so only these two),
/// any number of JS `\s` characters ([`is_js_whitespace`]: JS `\s` = WhiteSpace + LineTerminator, incl. U+FEFF and
/// not U+0085), an optional `/`, `>`, end of input (`$` without the `m` flag).
pub fn is_html_line_break_tag(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix('<') else {
        return false;
    };
    let mut chars = rest.chars();
    if !matches!(chars.next(), Some('b' | 'B')) || !matches!(chars.next(), Some('r' | 'R')) {
        return false;
    }
    let rest = chars.as_str().trim_start_matches(is_js_whitespace);
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    rest == ">"
}

/// `SPACES_AND_TABS_ONLY_PATTERN = /^[ \t]*$/`.
pub fn is_spaces_and_tabs_only(text: &str) -> bool {
    text.chars().all(|c| c == ' ' || c == '\t')
}

// ---------------------------------------------------------------------------------------------------------------
// convert-markdown-inline-tokens.util.ts
// ---------------------------------------------------------------------------------------------------------------

fn token_type(token: &Value) -> &str {
    token.get("type").and_then(Value::as_str).unwrap_or("")
}

fn token_str<'t>(token: &'t Value, key: &str) -> &'t str {
    token.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `getChildTokens`: `token.tokens` when it is an array, else `[]`.
pub fn get_child_tokens(token: &Value) -> &[Value] {
    match token.get("tokens") {
        Some(Value::Array(tokens)) => tokens,
        _ => &[],
    }
}

/// `isImageToken`: an image whose `href` may be stored.
pub fn is_image_token(token: &Value, urls: &dyn SafeUrl) -> bool {
    token_type(token) == "image" && is_storable_rich_text_url(token.get("href"), urls)
}

/// `splitAroundImages`: lifts storable images out of a token's children (recursively), cutting the token into
/// copies (`{ ...token, tokens: part }`) around them.
pub fn split_around_images(token: &Value, urls: &dyn SafeUrl) -> Vec<Value> {
    let child_tokens = get_child_tokens(token);
    if is_image_token(token, urls) || child_tokens.is_empty() {
        return vec![token.clone()];
    }
    let mut parts = Vec::new();
    let mut pending: Vec<Value> = Vec::new();
    let flush = |pending: &mut Vec<Value>, parts: &mut Vec<Value>| {
        if !pending.is_empty() {
            let mut part = token.clone();
            if let Value::Object(map) = &mut part {
                map.insert("tokens".into(), Value::Array(std::mem::take(pending)));
            }
            parts.push(part);
        }
    };
    for child_part in child_tokens
        .iter()
        .flat_map(|child| split_around_images(child, urls))
    {
        if is_image_token(&child_part, urls) {
            flush(&mut pending, &mut parts);
            parts.push(child_part);
        } else {
            pending.push(child_part);
        }
    }
    flush(&mut pending, &mut parts);
    parts
}

/// `InlineRun`.
#[derive(Clone)]
struct InlineRun {
    text: String,
    styles: Vec<&'static str>,
    href: Option<String>,
}

/// `STYLE_BY_TOKEN_TYPE`. (Upstream indexes a plain object, so a token type named like an `Object.prototype`
/// member would read a function; marked has no such token type.)
fn style_by_token_type(token_type: &str) -> Option<&'static str> {
    match token_type {
        "strong" => Some(MARK_BOLD),
        "em" => Some(MARK_ITALIC),
        "del" => Some(MARK_STRIKE),
        _ => None,
    }
}

fn storable_href_or(token: &Value, href: &Option<String>, urls: &dyn SafeUrl) -> Option<String> {
    if is_storable_rich_text_url(token.get("href"), urls) {
        Some(token_str(token, "href").to_string())
    } else {
        href.clone()
    }
}

/// `collectInlineRuns`.
fn collect_inline_runs(
    tokens: &[Value],
    styles: &[&'static str],
    href: &Option<String>,
    runs: &mut Vec<InlineRun>,
    libraries: MarkdownImportLibraries<'_>,
) {
    let run = |text: String, styles: &[&'static str], href: &Option<String>| InlineRun {
        text,
        styles: styles.to_vec(),
        href: href.clone(),
    };
    for token in tokens {
        if let Some(style) = style_by_token_type(token_type(token)) {
            let mut nested = styles.to_vec();
            nested.push(style);
            collect_inline_runs(get_child_tokens(token), &nested, href, runs, libraries);
            continue;
        }
        match token_type(token) {
            "text" => match token.get("tokens") {
                Some(Value::Array(children)) if !children.is_empty() => {
                    collect_inline_runs(children, styles, href, runs, libraries)
                }
                _ => {
                    let text = token_str(token, "text");
                    let text = if js_truthy(token.get("escaped")) {
                        text.to_string()
                    } else {
                        libraries.entities.decode_html_strict(text)
                    };
                    runs.push(run(text, styles, href));
                }
            },
            "escape" => runs.push(run(token_str(token, "text").to_string(), styles, href)),
            "codespan" => runs.push(InlineRun {
                text: token_str(token, "text").to_string(),
                styles: vec![MARK_CODE],
                href: None,
            }),
            "br" => runs.push(run("\n".to_string(), styles, href)),
            "html" => {
                let raw = token_str(token, "raw");
                let text = if is_html_line_break_tag(raw) {
                    "\n"
                } else {
                    raw
                };
                runs.push(run(text.to_string(), styles, href));
            }
            "link" => {
                let link_href = storable_href_or(token, href, libraries.urls);
                collect_inline_runs(get_child_tokens(token), styles, &link_href, runs, libraries);
            }
            "image" => {
                let text = token_str(token, "text");
                let text = if text.is_empty() {
                    token_str(token, "href")
                } else {
                    text
                };
                let image_href = storable_href_or(token, href, libraries.urls);
                runs.push(run(text.to_string(), styles, &image_href));
            }
            "checkbox" => {}
            _ => runs.push(run(token_str(token, "raw").to_string(), styles, href)),
        }
    }
}

/// `isSameRunFormat`.
fn is_same_run_format(first: &InlineRun, second: &InlineRun) -> bool {
    first.href == second.href
        && first.styles.len() == second.styles.len()
        && first
            .styles
            .iter()
            .all(|style| second.styles.contains(style))
}

/// `convertRunToMarks`.
fn convert_run_to_marks(run: &InlineRun) -> Vec<Value> {
    let mut marks: Vec<Value> = run.styles.iter().map(|style| mark_of_type(style)).collect();
    if let Some(href) = &run.href {
        marks.push(json!({ "type": MARK_LINK, "attrs": { "href": href } }));
    }
    marks
}

/// `convertMarkdownInlineTokens`: inline tokens to runs, adjacent runs of one format merged, then text nodes.
pub fn convert_markdown_inline_tokens(
    tokens: &[Value],
    libraries: MarkdownImportLibraries<'_>,
) -> Vec<Value> {
    let mut runs = Vec::new();
    collect_inline_runs(tokens, &[], &None, &mut runs, libraries);
    let mut merged: Vec<InlineRun> = Vec::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        match merged.last_mut() {
            Some(last) if is_same_run_format(last, &run) => last.text.push_str(&run.text),
            _ => merged.push(run),
        }
    }
    merged
        .iter()
        .flat_map(|run| convert_text_to_tiptap_nodes(&run.text, &convert_run_to_marks(run)))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// convert-markdown-to-rich-text-document.util.ts
// ---------------------------------------------------------------------------------------------------------------

/// `isBlankContent`: only hard breaks and text of spaces / tabs (a node without text counts as `''`).
fn is_blank_content(content: &[Value]) -> bool {
    content.iter().all(|node| {
        node.get("type").and_then(Value::as_str) == Some(NODE_HARD_BREAK)
            || is_spaces_and_tabs_only(node.get("text").and_then(Value::as_str).unwrap_or(""))
    })
}

/// `createParagraphNode`.
fn create_paragraph_node(content: Vec<Value>) -> Value {
    if content.is_empty() {
        node_of_type(NODE_PARAGRAPH)
    } else {
        json!({ "type": NODE_PARAGRAPH, "content": content })
    }
}

/// `convertImage`.
fn convert_image(image: &Value) -> Value {
    let text = token_str(image, "text");
    json!({
        "type": NODE_IMAGE,
        "attrs": {
            "src": image.get("href").cloned().unwrap_or(Value::Null),
            "alt": if text.is_empty() { Value::Null } else { Value::String(text.to_string()) },
        },
    })
}

/// `convertParagraph`: inline tokens, with storable images lifted out as their own nodes; blank paragraphs dropped.
fn convert_paragraph(tokens: &[Value], libraries: MarkdownImportLibraries<'_>) -> Vec<Value> {
    let mut nodes = Vec::new();
    let mut pending: Vec<Value> = Vec::new();
    let flush = |pending: &mut Vec<Value>, nodes: &mut Vec<Value>| {
        let content = convert_markdown_inline_tokens(pending, libraries);
        if !is_blank_content(&content) {
            nodes.push(create_paragraph_node(content));
        }
        pending.clear();
    };
    for token in tokens
        .iter()
        .flat_map(|token| split_around_images(token, libraries.urls))
    {
        if !is_image_token(&token, libraries.urls) {
            pending.push(token);
            continue;
        }
        flush(&mut pending, &mut nodes);
        nodes.push(convert_image(&token));
    }
    flush(&mut pending, &mut nodes);
    nodes
}

/// `convertListItem`.
fn convert_list_item(item: &Value, libraries: MarkdownImportLibraries<'_>) -> Value {
    let tokens: Vec<&Value> = get_child_tokens(item)
        .iter()
        .filter(|token| !matches!(token_type(token), "checkbox" | "space"))
        .collect();
    let first_token = tokens.first();
    let has_inline_first_token =
        first_token.is_some_and(|token| matches!(token_type(token), "text" | "paragraph"));
    let inline_parts: Vec<Value> = match first_token {
        Some(token) if has_inline_first_token => get_child_tokens(token)
            .iter()
            .flat_map(|child| split_around_images(child, libraries.urls))
            .collect(),
        _ => Vec::new(),
    };
    let (images, others): (Vec<Value>, Vec<Value>) = inline_parts
        .into_iter()
        .partition(|token| is_image_token(token, libraries.urls));
    let mut content = vec![create_paragraph_node(convert_markdown_inline_tokens(
        &others, libraries,
    ))];
    content.extend(images.iter().map(convert_image));
    let rest: Vec<Value> = tokens
        .iter()
        .skip(usize::from(has_inline_first_token))
        .map(|token| (*token).clone())
        .collect();
    content.extend(convert_block_tokens(&rest, libraries));

    if js_truthy(item.get("task")) {
        let checked = match item.get("checked") {
            None | Some(Value::Null) => Value::Bool(false),
            Some(checked) => checked.clone(),
        };
        json!({ "type": NODE_TASK_ITEM, "attrs": { "checked": checked }, "content": content })
    } else {
        json!({ "type": NODE_LIST_ITEM, "content": content })
    }
}

/// `getListNodeType`.
fn get_list_node_type(list: &Value, item: &Value) -> &'static str {
    if js_truthy(item.get("task")) {
        NODE_TASK_LIST
    } else if js_truthy(list.get("ordered")) {
        NODE_ORDERED_LIST
    } else {
        NODE_BULLET_LIST
    }
}

/// `convertList`: consecutive items of one kind share a list node; `start` (`Number(list.start)`, kept when an
/// integer other than 1) goes on the first node only, and only if it is an ordered list.
fn convert_list(list: &Value, libraries: MarkdownImportLibraries<'_>) -> Vec<Value> {
    let mut nodes: Vec<Value> = Vec::new();
    let start = list.get("start").map(js_number).unwrap_or(f64::NAN);
    let has_custom_start = start.is_finite() && start.fract() == 0.0 && start != 1.0;
    let items: &[Value] = match list.get("items") {
        Some(Value::Array(items)) => items,
        _ => &[],
    };
    for item in items {
        let list_node_type = get_list_node_type(list, item);
        if let Some(last) = nodes.last_mut() {
            if last.get("type").and_then(Value::as_str) == Some(list_node_type) {
                let converted = convert_list_item(item, libraries);
                if let Some(Value::Array(content)) = last.get_mut("content") {
                    content.push(converted);
                }
                continue;
            }
        }
        let mut list_node = Map::new();
        list_node.insert("type".into(), Value::String(list_node_type.into()));
        list_node.insert(
            "content".into(),
            Value::Array(vec![convert_list_item(item, libraries)]),
        );
        if list_node_type == NODE_ORDERED_LIST && nodes.is_empty() && has_custom_start {
            list_node.insert("attrs".into(), json!({ "start": js_number_value(start) }));
        }
        nodes.push(Value::Object(list_node));
    }
    nodes
}

/// `convertTable`: a header row of `tableHeader` cells, then `tableCell` rows; `center` / `right` column
/// alignment goes on the cell's paragraph.
fn convert_table(table: &Value, libraries: MarkdownImportLibraries<'_>) -> Value {
    let align: &[Value] = match table.get("align") {
        Some(Value::Array(align)) => align,
        _ => &[],
    };
    let to_row = |cells: &[Value], cell_type: &str| -> Value {
        let content: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(column_index, cell)| {
                let text_align = align.get(column_index).and_then(Value::as_str);
                let mut paragraph = create_paragraph_node(convert_markdown_inline_tokens(
                    get_child_tokens(cell),
                    libraries,
                ));
                if let (Some(align @ ("center" | "right")), Value::Object(map)) =
                    (text_align, &mut paragraph)
                {
                    map.insert("attrs".into(), json!({ "textAlign": align }));
                }
                json!({ "type": cell_type, "content": [paragraph] })
            })
            .collect();
        json!({ "type": NODE_TABLE_ROW, "content": content })
    };
    let as_cells = |value: Option<&Value>| -> Vec<Value> {
        match value {
            Some(Value::Array(cells)) => cells.clone(),
            _ => Vec::new(),
        }
    };
    let mut content = vec![to_row(&as_cells(table.get("header")), NODE_TABLE_HEADER)];
    if let Some(Value::Array(rows)) = table.get("rows") {
        for row in rows {
            content.push(to_row(&as_cells(Some(row)), NODE_TABLE_CELL));
        }
    }
    json!({ "type": NODE_TABLE, "content": content })
}

/// `convertBlockquote`.
fn convert_blockquote(tokens: &[Value], libraries: MarkdownImportLibraries<'_>) -> Value {
    let content = convert_block_tokens(tokens, libraries);
    let content = if content.is_empty() {
        vec![create_paragraph_node(Vec::new())]
    } else {
        content
    };
    json!({ "type": NODE_BLOCKQUOTE, "content": content })
}

/// `token.tokens ?? fallback`.
fn tokens_or<'t>(token: &'t Value, fallback: &'t [Value]) -> &'t [Value] {
    match token.get("tokens") {
        None | Some(Value::Null) => fallback,
        Some(Value::Array(tokens)) => tokens,
        Some(_) => &[],
    }
}

/// `convertBlockTokens`.
fn convert_block_tokens(tokens: &[Value], libraries: MarkdownImportLibraries<'_>) -> Vec<Value> {
    tokens
        .iter()
        .flat_map(|token| -> Vec<Value> {
            match token_type(token) {
                "space" | "def" => Vec::new(),
                "heading" => {
                    let depth = token.get("depth").map(js_number).unwrap_or(f64::NAN);
                    let level = if depth.is_nan() {
                        f64::NAN
                    } else {
                        depth.min(RICH_TEXT_MAX_HEADING_LEVEL)
                    };
                    vec![json!({
                        "type": NODE_HEADING,
                        "attrs": { "level": js_number_value(level) },
                        "content": convert_markdown_inline_tokens(tokens_or(token, &[]), libraries),
                    })]
                }
                "paragraph" | "text" => {
                    convert_paragraph(tokens_or(token, std::slice::from_ref(token)), libraries)
                }
                "code" => {
                    let text = token_str(token, "text");
                    let language = match token.get("lang") {
                        Some(Value::String(lang)) if !lang.is_empty() => {
                            Value::String(lang.clone())
                        }
                        _ => Value::Null,
                    };
                    let content = if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![json!({ "type": NODE_TEXT, "text": text })]
                    };
                    vec![json!({
                        "type": NODE_CODE_BLOCK,
                        "attrs": { "language": language },
                        "content": content,
                    })]
                }
                "hr" => vec![node_of_type(NODE_DIVIDER)],
                "blockquote" => vec![convert_blockquote(tokens_or(token, &[]), libraries)],
                "list" => convert_list(token, libraries),
                "table" => vec![convert_table(token, libraries)],
                _ => {
                    let raw = token_str(token, "raw");
                    let text_token = json!({
                        "type": "text",
                        "raw": raw,
                        "text": js_trim_end(raw),
                        "escaped": true,
                    });
                    convert_paragraph(&[text_token], libraries)
                }
            }
        })
        .collect()
}

/// `convertMarkdownToRichTextDocument(markdown)`.
pub fn convert_markdown_to_rich_text_document(
    markdown: &str,
    libraries: MarkdownImportLibraries<'_>,
) -> Result<Value, MarkdownLexError> {
    let tokens = libraries.lexer.lex(markdown)?;
    let content = convert_block_tokens(&tokens, libraries);
    let content = if content.is_empty() {
        vec![create_paragraph_node(Vec::new())]
    } else {
        content
    };
    Ok(json!({
        "type": NODE_DOCUMENT,
        "attrs": { "schemaVersion": TIPTAP_DOCUMENT_SCHEMA_VERSION },
        "content": content,
    }))
}

/// Test-only implementations of the library traits, answering from golden rows.
#[cfg(test)]
pub mod oracle {
    use super::{HtmlEntityDecoder, MarkdownLexError, MarkdownLexer};
    use serde_json::Value;
    use std::collections::HashMap;

    /// The tokens the real marked lexer produced, keyed by input. Panics on an input that was not recorded.
    #[derive(Default)]
    pub struct RecordedLexer {
        tokens: HashMap<String, Vec<Value>>,
    }

    impl RecordedLexer {
        pub fn add(&mut self, markdown: &str, tokens: &Value) {
            self.tokens.insert(
                markdown.to_string(),
                tokens.as_array().expect("token list").clone(),
            );
        }
    }

    impl MarkdownLexer for RecordedLexer {
        fn lex(&self, markdown: &str) -> Result<Vec<Value>, MarkdownLexError> {
            Ok(self
                .tokens
                .get(markdown)
                .unwrap_or_else(|| panic!("no recorded marked tokens for {markdown:?}"))
                .clone())
        }
    }

    /// `decodeHTMLStrict` answers of `tail-html-entities.json`. Panics on a text that was not recorded.
    pub struct RecordedEntities {
        answers: HashMap<String, String>,
    }

    pub const ENTITIES: &str = include_str!("../../../contract/js-golden/tail-html-entities.json");

    impl RecordedEntities {
        pub fn load() -> Self {
            let answers = crate::rich_text_support::oracle::rows(ENTITIES)
                .iter()
                .map(|row| {
                    (
                        row["input"].as_str().unwrap().to_string(),
                        row["output"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            RecordedEntities { answers }
        }

        pub fn recorded(&self) -> usize {
            self.answers.len()
        }
    }

    impl HtmlEntityDecoder for RecordedEntities {
        fn decode_html_strict(&self, text: &str) -> String {
            self.answers
                .get(text)
                .unwrap_or_else(|| panic!("decodeHTMLStrict({text:?}) was not recorded"))
                .clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::oracle::{RecordedEntities, RecordedLexer};
    use super::*;
    use crate::rich_text_document_schema::rich_text_document_schema_safe_parse;
    use crate::rich_text_support::oracle::{rows, RecordedSafeUrl};

    const GOLDEN: &str = include_str!("../../../contract/js-golden/tail-rich-text-markdown.json");

    struct Oracles {
        lexer: RecordedLexer,
        entities: RecordedEntities,
        urls: RecordedSafeUrl,
    }

    impl Oracles {
        fn from_rows(rows: &[Value]) -> Self {
            let mut lexer = RecordedLexer::default();
            for row in rows {
                lexer.add(row["input"].as_str().unwrap(), &row["tokens"]);
            }
            Oracles {
                lexer,
                entities: RecordedEntities::load(),
                urls: RecordedSafeUrl::from_rows(rows.iter()),
            }
        }

        fn libraries(&self) -> MarkdownImportLibraries<'_> {
            MarkdownImportLibraries {
                lexer: &self.lexer,
                entities: &self.entities,
                urls: &self.urls,
            }
        }
    }

    /// The spec's `convert`: the document must pass the schema; its content is returned.
    fn convert(markdown: &str) -> Value {
        let oracles = Oracles::from_rows(&rows(GOLDEN));
        let document =
            convert_markdown_to_rich_text_document(markdown, oracles.libraries()).unwrap();
        assert!(rich_text_document_schema_safe_parse(Some(&document), &oracles.urls).is_ok());
        document["content"].clone()
    }

    fn text(value: &str) -> Value {
        json!({ "type": "text", "text": value })
    }

    fn text_marked(value: &str, marks: Value) -> Value {
        json!({ "type": "text", "text": value, "marks": marks })
    }

    fn paragraph(content: Value) -> Value {
        json!({ "type": "paragraph", "content": content })
    }

    fn list_item(content: Value) -> Value {
        json!({ "type": "listItem", "content": content })
    }

    fn link(href: &str) -> Value {
        json!({ "type": "link", "attrs": { "href": href } })
    }

    #[test]
    fn should_convert_headings_and_inline_styles() {
        assert_eq!(
            convert(
                "## Title\n\n**bold *both*** ~~gone~~ `code` [link **x**](https://example.com)"
            ),
            json!([
                { "type": "heading", "attrs": { "level": 2 }, "content": [text("Title")] },
                paragraph(json!([
                    text_marked("bold ", json!([{ "type": "bold" }])),
                    text_marked("both", json!([{ "type": "bold" }, { "type": "italic" }])),
                    text(" "),
                    text_marked("gone", json!([{ "type": "strike" }])),
                    text(" "),
                    text_marked("code", json!([{ "type": "code" }])),
                    text(" "),
                    text_marked("link ", json!([link("https://example.com")])),
                    text_marked("x", json!([{ "type": "bold" }, link("https://example.com")])),
                ])),
            ])
        );
    }

    #[test]
    fn should_turn_soft_and_hard_line_breaks_into_hard_breaks() {
        assert_eq!(
            convert("first  \nsecond\nthird"),
            json!([paragraph(json!([
                text("first"),
                { "type": "hardBreak" },
                text("second"),
                { "type": "hardBreak" },
                text("third"),
            ]))])
        );
    }

    #[test]
    fn should_convert_ordered_nested_and_task_lists() {
        assert_eq!(
            convert("3. three\n4. four\n   - nested\n\n- [x] done"),
            json!([
                { "type": "orderedList", "attrs": { "start": 3 }, "content": [
                    list_item(json!([paragraph(json!([text("three")]))])),
                    list_item(json!([
                        paragraph(json!([text("four")])),
                        { "type": "bulletList", "content": [list_item(json!([paragraph(json!([text("nested")]))]))] },
                    ])),
                ] },
                { "type": "taskList", "content": [
                    { "type": "taskItem", "attrs": { "checked": true }, "content": [paragraph(json!([text("done")]))] },
                ] },
            ])
        );
    }

    #[test]
    fn should_only_nest_under_an_ordered_item_when_indented_past_its_marker() {
        let list_types = |markdown: &str| -> Value {
            Value::Array(
                convert(markdown)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|node| {
                        let nested: Vec<Value> = node["content"][0]["content"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .skip(1)
                            .map(|child| child["type"].clone())
                            .collect();
                        json!({ "type": node["type"], "nestedTypes": nested })
                    })
                    .collect(),
            )
        };
        assert_eq!(
            list_types("1. first\n  - two spaces"),
            json!([{ "type": "orderedList", "nestedTypes": [] }, { "type": "bulletList", "nestedTypes": [] }])
        );
        assert_eq!(
            list_types("1. first\n   - three spaces"),
            json!([{ "type": "orderedList", "nestedTypes": ["bulletList"] }])
        );
    }

    #[test]
    fn should_turn_bare_urls_into_links() {
        assert_eq!(
            convert("see https://example.com"),
            json!([paragraph(json!([
                text("see "),
                text_marked("https://example.com", json!([link("https://example.com")])),
            ]))])
        );
    }

    #[test]
    fn should_keep_only_the_code_mark_on_inline_code_even_inside_a_link() {
        assert_eq!(
            convert("**bold `code`** [link `code`](https://example.com)"),
            json!([paragraph(json!([
                text_marked("bold ", json!([{ "type": "bold" }])),
                text_marked("code", json!([{ "type": "code" }])),
                text(" "),
                text_marked("link ", json!([link("https://example.com")])),
                text_marked("code", json!([{ "type": "code" }])),
            ]))])
        );
    }

    #[test]
    fn should_keep_images_inside_list_items_after_the_item_text() {
        assert_eq!(
            convert("- item ![logo](https://example.com/logo.png)"),
            json!([{ "type": "bulletList", "content": [list_item(json!([
                paragraph(json!([text("item ")])),
                { "type": "image", "attrs": { "src": "https://example.com/logo.png", "alt": "logo" } },
            ]))] }])
        );
    }

    #[test]
    fn should_drop_urls_the_rich_text_validator_would_reject() {
        assert_eq!(
            convert("[click](javascript:alert%281%29) ![pixel](javascript:alert%281%29) [ok](https://example.com)"),
            json!([paragraph(json!([
                text("click pixel "),
                text_marked("ok", json!([link("https://example.com")])),
            ]))])
        );
    }

    #[test]
    fn should_drop_urls_longer_than_the_rich_text_validator_accepts() {
        let long_url = format!("https://example.com/{}", "a".repeat(4_000));
        assert_eq!(
            convert(&format!("[long]({long_url}) ![big]({long_url})")),
            json!([paragraph(json!([text("long big")]))])
        );
    }

    #[test]
    fn should_keep_the_blocks_of_a_quote_in_source_order() {
        assert_eq!(
            convert("> before\n>\n> - middle\n>\n> after"),
            json!([{ "type": "blockquote", "content": [
                paragraph(json!([text("before")])),
                { "type": "bulletList", "content": [list_item(json!([paragraph(json!([text("middle")]))]))] },
                paragraph(json!([text("after")])),
            ] }])
        );
    }

    #[test]
    fn should_keep_text_and_nested_images_in_source_order() {
        let types: Vec<Value> = convert("**before ![logo](https://example.com/logo.png) after**")
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["type"].clone())
            .collect();
        assert_eq!(
            types,
            vec![json!("paragraph"), json!("image"), json!("paragraph")]
        );
    }

    #[test]
    fn should_convert_tables_with_their_column_alignment() {
        assert_eq!(
            convert("| Plan | Seats |\n|---|--:|\n| Pro | 10 |"),
            json!([{ "type": "table", "content": [
                { "type": "tableRow", "content": [
                    { "type": "tableHeader", "content": [paragraph(json!([text("Plan")]))] },
                    { "type": "tableHeader", "content": [
                        { "type": "paragraph", "content": [text("Seats")], "attrs": { "textAlign": "right" } },
                    ] },
                ] },
                { "type": "tableRow", "content": [
                    { "type": "tableCell", "content": [paragraph(json!([text("Pro")]))] },
                    { "type": "tableCell", "content": [
                        { "type": "paragraph", "content": [text("10")], "attrs": { "textAlign": "right" } },
                    ] },
                ] },
            ] }])
        );
    }

    #[test]
    fn should_convert_code_blocks_and_dividers() {
        assert_eq!(
            convert("```ts\nconst a = 1;\n```\n\n---"),
            json!([
                { "type": "codeBlock", "attrs": { "language": "ts" }, "content": [text("const a = 1;")] },
                { "type": "divider" },
            ])
        );
    }

    #[test]
    fn should_keep_raw_html_as_literal_text() {
        assert_eq!(
            convert("Hello <b>world</b>\n\n<div>\n<p>raw</p>\n</div>"),
            json!([
                paragraph(json!([text("Hello <b>world</b>")])),
                paragraph(json!([
                    text("<div>"),
                    { "type": "hardBreak" },
                    text("<p>raw</p>"),
                    { "type": "hardBreak" },
                    text("</div>"),
                ])),
            ])
        );
    }

    #[test]
    fn should_turn_inline_br_tags_into_hard_breaks() {
        assert_eq!(
            convert("A<br>B<BR/>C<br />D"),
            json!([paragraph(json!([
                text("A"),
                { "type": "hardBreak" },
                text("B"),
                { "type": "hardBreak" },
                text("C"),
                { "type": "hardBreak" },
                text("D"),
            ]))])
        );
    }

    #[test]
    fn should_keep_a_paragraph_holding_only_a_non_breaking_space() {
        assert_eq!(
            convert("A\n\n&nbsp;\n\nB"),
            json!([
                paragraph(json!([text("A")])),
                paragraph(json!([text("\u{00A0}")])),
                paragraph(json!([text("B")])),
            ])
        );
    }

    #[test]
    fn should_keep_an_escaped_non_breaking_space_entity_as_literal_text() {
        assert_eq!(
            convert("\\&nbsp;"),
            json!([paragraph(json!([text("&nbsp;")]))])
        );
    }

    #[test]
    fn should_decode_valid_html_entities_in_text() {
        assert_eq!(
            convert("AT&T &amp; &#35; &notreal; &amp"),
            json!([paragraph(json!([text("AT&T & # &notreal; &amp")]))])
        );
    }

    #[test]
    fn should_keep_html_entities_literal_in_code_and_raw_html() {
        assert_eq!(
            convert("`&amp;`\n\n<div>&amp;</div>"),
            json!([
                paragraph(json!([text_marked("&amp;", json!([{ "type": "code" }]))])),
                paragraph(json!([text("<div>&amp;</div>")])),
            ])
        );
    }

    #[test]
    fn should_return_a_single_empty_paragraph_for_empty_markdown() {
        assert_eq!(convert(""), json!([{ "type": "paragraph" }]));
    }

    // ---- golden replay ----

    #[test]
    fn golden_tail_rich_text_markdown() {
        let rows = rows(GOLDEN);
        let entities = RecordedEntities::load();
        let mut replayed = 0;
        for (index, row) in rows.iter().enumerate() {
            let input = row["input"].as_str().unwrap();
            let mut lexer = RecordedLexer::default();
            lexer.add(input, &row["tokens"]);
            let urls = RecordedSafeUrl::from_rows([row]);
            let libraries = MarkdownImportLibraries {
                lexer: &lexer,
                entities: &entities,
                urls: &urls,
            };
            let document = convert_markdown_to_rich_text_document(input, libraries).unwrap();
            assert_eq!(document, row["output"], "row {index}: {input:?}");
            assert_eq!(
                document.to_string(),
                row["output"].to_string(),
                "row {index}: key order"
            );
            replayed += 1;
        }
        assert_eq!(replayed, 506);
    }

    /// The decoder table is the oracle of the trait: it is complete for the corpus (every lookup above succeeded)
    /// and holds the generated entity classes.
    #[test]
    fn golden_tail_html_entities() {
        let table = RecordedEntities::load();
        assert_eq!(table.recorded(), 843);
        assert_eq!(rows(super::oracle::ENTITIES).len(), 843);
        assert_eq!(table.decode_html_strict("&amp;"), "&");
        assert_eq!(table.decode_html_strict("&notreal;"), "&notreal;");
        assert_eq!(table.decode_html_strict("&nbsp"), "&nbsp");
    }

    #[test]
    fn line_break_tag_and_blank_patterns() {
        for raw in [
            "<br>",
            "<BR/>",
            "<br />",
            "<bR>",
            "<br\t/>",
            "<br\u{feff}>",
            "<br\u{2028}>",
        ] {
            assert!(is_html_line_break_tag(raw), "{raw:?}");
        }
        for raw in [
            "<br",
            "<brx>",
            "<br>\n",
            " <br>",
            "<br\u{85}>",
            "<b r>",
            "<",
            "",
        ] {
            assert!(!is_html_line_break_tag(raw), "{raw:?}");
        }
        assert!(is_spaces_and_tabs_only(""));
        assert!(is_spaces_and_tabs_only(" \t "));
        assert!(!is_spaces_and_tabs_only("\u{a0}"));
    }
}
