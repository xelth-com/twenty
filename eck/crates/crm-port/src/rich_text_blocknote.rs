//! Q-040 `rich_text_blocknote`: a stored BlockNote JSON string (the legacy rich text format) to the TipTap-shaped
//! rich text document.
//!
//! Ports `packages/twenty-shared/src/utils/tiptap/convert-blocknote-to-rich-text-document.ts`
//! (`convertBlockNoteToRichTextDocument` -> [`convert_blocknote_to_rich_text_document`], with every private helper
//! under its snake_case name). The constants, `convertTextToTipTapNodes`, `isStorableRichTextUrl` and `parseJson`
//! are in [`crate::rich_text_support`]; the zod schema `richTextDocumentSchema` that the spec checks every result
//! against is [`crate::rich_text_document_schema`].
//!
//! Library calls: `isSafeUrl` (WHATWG `URL`) is the trait [`SafeUrl`]; `JSON.parse` is serde_json with JS number
//! semantics ([`crate::rich_text_support::js_json_parse`], differences listed there).
//!
//! JS helpers, read from source: `isPlainObject` (`twenty-shared/src/utils/typeguard/isPlainObject.ts`: object,
//! not null, not an array), `isDefined` (`!== undefined && !== null`), `isString` / `isNumber` (`@sniptt/guards`
//! 0.2.0 `primitives.js` lines 13-19: `typeof`, NaN excluded), `isNonEmptyString` (`convenience.js`),
//! `Math.trunc` / `Math.min` / `Math.max` (no NaN can reach them: the arguments passed `isNumber`), `Number.isInteger`.

use crate::rich_text_support::{
    as_js_number, as_non_empty_string, convert_text_to_tiptap_nodes, is_storable_rich_text_url,
    js_number_value, mark_of_type, node_of_type, parse_json, SafeUrl, MARK_BOLD, MARK_CODE,
    MARK_ITALIC, MARK_LINK, MARK_STRIKE, MARK_TEXT_STYLE, MARK_UNDERLINE, NODE_BLOCKQUOTE,
    NODE_BULLET_LIST, NODE_CODE_BLOCK, NODE_DIVIDER, NODE_DOCUMENT, NODE_FILE, NODE_HARD_BREAK,
    NODE_HEADING, NODE_IMAGE, NODE_LIST_ITEM, NODE_MENTION_TAG, NODE_ORDERED_LIST, NODE_PARAGRAPH,
    NODE_TABLE, NODE_TABLE_CELL, NODE_TABLE_HEADER, NODE_TABLE_ROW, NODE_TASK_ITEM, NODE_TASK_LIST,
    NODE_TEXT, NODE_TOGGLE, RICH_TEXT_COLORS, RICH_TEXT_INDENTABLE_NODE_TYPES,
    RICH_TEXT_MAX_HEADING_LEVEL, RICH_TEXT_MAX_INDENT_LEVEL, RICH_TEXT_TEXT_ALIGNMENTS,
    TIPTAP_DOCUMENT_SCHEMA_VERSION,
};
use serde_json::{json, Map, Value};

type Object = Map<String, Value>;

/// `BlockNoteColors`: the block's colours, inherited by its text runs.
#[derive(Clone, Copy, Default)]
struct BlockNoteColors<'a> {
    text_color: Option<&'a str>,
    background_color: Option<&'a str>,
}

/// `toObjects`: the plain-object items of an array; `[]` for anything else.
fn to_objects(value: Option<&Value>) -> Vec<&Object> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_object).collect(),
        _ => Vec::new(),
    }
}

static EMPTY: std::sync::OnceLock<Object> = std::sync::OnceLock::new();

fn empty_object() -> &'static Object {
    EMPTY.get_or_init(Object::new)
}

/// `readProps`.
fn read_props(object: &Object) -> &Object {
    object
        .get("props")
        .and_then(Value::as_object)
        .unwrap_or_else(|| empty_object())
}

/// `readColor`: one of `RICH_TEXT_COLORS`.
fn read_color(value: Option<&Value>) -> Option<&'static str> {
    let text = value?.as_str()?;
    RICH_TEXT_COLORS
        .iter()
        .copied()
        .find(|color| *color == text)
}

/// `readTextAlign`: an alignment other than `left`.
fn read_text_align(value: Option<&Value>) -> Option<&'static str> {
    let text = value?.as_str()?;
    RICH_TEXT_TEXT_ALIGNMENTS
        .iter()
        .copied()
        .find(|alignment| *alignment != "left" && *alignment == text)
}

fn read_block_colors(props: &Object) -> BlockNoteColors<'static> {
    BlockNoteColors {
        text_color: read_color(props.get("textColor")),
        background_color: read_color(props.get("backgroundColor")),
    }
}

/// `createNode`: `attrs` when defined, `content` when non-empty.
fn create_node(node_type: &str, attrs: Option<Value>, content: Vec<Value>) -> Value {
    let mut node = Object::new();
    node.insert("type".into(), Value::String(node_type.into()));
    if let Some(attrs) = attrs {
        node.insert("attrs".into(), attrs);
    }
    if !content.is_empty() {
        node.insert("content".into(), Value::Array(content));
    }
    Value::Object(node)
}

fn is_true(value: Option<&Value>) -> bool {
    value == Some(&Value::Bool(true))
}

/// `convertStylesToMarks`: `code` alone (outside a link) excludes every other mark.
fn convert_styles_to_marks(
    styles: &Object,
    inherited_colors: BlockNoteColors<'_>,
    is_inside_link: bool,
) -> Vec<Value> {
    if is_true(styles.get("code")) && !is_inside_link {
        return vec![mark_of_type(MARK_CODE)];
    }
    let mut marks = Vec::new();
    for (key, mark) in [
        ("bold", MARK_BOLD),
        ("italic", MARK_ITALIC),
        ("underline", MARK_UNDERLINE),
        ("strike", MARK_STRIKE),
    ] {
        if is_true(styles.get(key)) {
            marks.push(mark_of_type(mark));
        }
    }
    let text_color = read_color(styles.get("textColor")).or(inherited_colors.text_color);
    let background_color =
        read_color(styles.get("backgroundColor")).or(inherited_colors.background_color);
    if text_color.is_some() || background_color.is_some() {
        marks.push(json!({
            "type": MARK_TEXT_STYLE,
            "attrs": { "textColor": text_color, "backgroundColor": background_color },
        }));
    }
    marks
}

/// `convertStyledText`.
fn convert_styled_text(
    styled_text: &Object,
    inherited_colors: BlockNoteColors<'_>,
    link_href: Option<&str>,
) -> Vec<Value> {
    let Some(Value::String(text)) = styled_text.get("text") else {
        return Vec::new();
    };
    let styles = styled_text
        .get("styles")
        .and_then(Value::as_object)
        .unwrap_or_else(|| empty_object());
    let mut marks = convert_styles_to_marks(styles, inherited_colors, link_href.is_some());
    if let Some(href) = link_href {
        marks.push(json!({ "type": MARK_LINK, "attrs": { "href": href } }));
    }
    convert_text_to_tiptap_nodes(text, &marks)
}

fn string_or(value: Option<&Value>, fallback: Value) -> Value {
    match value {
        Some(Value::String(text)) => Value::String(text.clone()),
        _ => fallback,
    }
}

/// `createMentionTagNode`.
fn create_mention_tag_node(props: &Object) -> Value {
    json!({
        "type": NODE_MENTION_TAG,
        "attrs": {
            "recordId": string_or(props.get("recordId"), Value::Null),
            "objectNameSingular": string_or(props.get("objectNameSingular"), Value::Null),
            "label": string_or(props.get("label"), Value::String(String::new())),
            "imageUrl": string_or(props.get("imageUrl"), Value::String(String::new())),
        },
    })
}

/// `convertInlineItem`.
fn convert_inline_item(
    inline_item: &Object,
    inherited_colors: BlockNoteColors<'_>,
    urls: &dyn SafeUrl,
) -> Vec<Value> {
    match inline_item.get("type").and_then(Value::as_str) {
        Some("text") => convert_styled_text(inline_item, inherited_colors, None),
        Some("link") => {
            let href = inline_item.get("href");
            let link_href = if is_storable_rich_text_url(href, urls) {
                href.and_then(Value::as_str)
            } else {
                None
            };
            match inline_item.get("content") {
                Some(Value::String(text)) => {
                    let mut styled = Object::new();
                    styled.insert("type".into(), Value::String("text".into()));
                    styled.insert("text".into(), Value::String(text.clone()));
                    convert_styled_text(&styled, inherited_colors, link_href)
                }
                content => to_objects(content)
                    .into_iter()
                    .flat_map(|styled| convert_styled_text(styled, inherited_colors, link_href))
                    .collect(),
            }
        }
        Some("mention") => vec![create_mention_tag_node(read_props(inline_item))],
        _ => Vec::new(),
    }
}

/// `convertInlineContent`: a string is one unstyled run; an array is a list of inline items.
fn convert_inline_content(
    content: Option<&Value>,
    inherited_colors: BlockNoteColors<'_>,
    urls: &dyn SafeUrl,
) -> Vec<Value> {
    match content {
        Some(Value::String(text)) => {
            let mut styled = Object::new();
            styled.insert("text".into(), Value::String(text.clone()));
            convert_styled_text(&styled, inherited_colors, None)
        }
        content => to_objects(content)
            .into_iter()
            .flat_map(|item| convert_inline_item(item, inherited_colors, urls))
            .collect(),
    }
}

fn create_paragraph_node(block: &Object, urls: &dyn SafeUrl) -> Value {
    let props = read_props(block);
    let text_align = read_text_align(props.get("textAlignment"));
    create_node(
        NODE_PARAGRAPH,
        text_align.map(|align| json!({ "textAlign": align })),
        convert_inline_content(block.get("content"), read_block_colors(props), urls),
    )
}

/// `Math.min(Math.max(Math.trunc(level), 1), 6)`, `1` when the level is not a number.
fn heading_level(props: &Object) -> Value {
    match as_js_number(props.get("level")) {
        Some(level) => js_number_value(level.trunc().clamp(1.0, RICH_TEXT_MAX_HEADING_LEVEL)),
        None => Value::from(1u64),
    }
}

fn create_heading_node(block: &Object, urls: &dyn SafeUrl) -> Value {
    let props = read_props(block);
    let text_align = read_text_align(props.get("textAlignment"));
    let level = heading_level(props);
    let attrs = match text_align {
        Some(align) => json!({ "level": level, "textAlign": align }),
        None => json!({ "level": level }),
    };
    create_node(
        NODE_HEADING,
        Some(attrs),
        convert_inline_content(block.get("content"), read_block_colors(props), urls),
    )
}

fn create_code_block_node(block: &Object, urls: &dyn SafeUrl) -> Value {
    let props = read_props(block);
    let code: String =
        convert_inline_content(block.get("content"), BlockNoteColors::default(), urls)
            .iter()
            .map(|node| {
                if node.get("type").and_then(Value::as_str) == Some(NODE_HARD_BREAK) {
                    "\n".to_string()
                } else {
                    node.get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                }
            })
            .collect();
    let language = as_non_empty_string(props.get("language"));
    let content = if code.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "type": NODE_TEXT, "text": code })]
    };
    create_node(
        NODE_CODE_BLOCK,
        Some(json!({ "language": language })),
        content,
    )
}

/// `readTableCell`: a bare array is a legacy cell's content.
fn read_table_cell(cell: Option<&Value>) -> Object {
    match cell {
        Some(Value::Array(items)) => {
            let mut object = Object::new();
            object.insert("content".into(), Value::Array(items.clone()));
            object
        }
        Some(Value::Object(object)) => object.clone(),
        _ => Object::new(),
    }
}

/// `readSpan`: an integer above 1, else 1.
fn read_span(value: Option<&Value>) -> Value {
    match as_js_number(value) {
        Some(span) if span.fract() == 0.0 && span > 1.0 => js_number_value(span),
        _ => Value::from(1u64),
    }
}

fn create_table_cell_node(
    cell: Option<&Value>,
    is_header: bool,
    column_width: Option<&Value>,
    urls: &dyn SafeUrl,
) -> Value {
    let table_cell = read_table_cell(cell);
    let props = read_props(&table_cell);
    let colspan = read_span(props.get("colspan"));
    let colwidth = match as_js_number(column_width) {
        Some(width) if colspan == 1u64 => json!([js_number_value(width)]),
        _ => Value::Null,
    };
    json!({
        "type": if is_header { NODE_TABLE_HEADER } else { NODE_TABLE_CELL },
        "attrs": { "colspan": colspan, "rowspan": read_span(props.get("rowspan")), "colwidth": colwidth },
        "content": [create_paragraph_node(&table_cell, urls)],
    })
}

fn create_table_nodes(table_content: Option<&Value>, urls: &dyn SafeUrl) -> Vec<Value> {
    let Some(Value::Object(table)) = table_content else {
        return Vec::new();
    };
    let header_row_count = as_js_number(table.get("headerRows")).unwrap_or(0.0);
    let header_column_count = as_js_number(table.get("headerCols")).unwrap_or(0.0);
    let column_widths: &[Value] = match table.get("columnWidths") {
        Some(Value::Array(widths)) => widths,
        _ => &[],
    };
    let rows: Vec<Value> = to_objects(table.get("rows"))
        .into_iter()
        .enumerate()
        .map(|(row_index, row)| {
            let cells: &[Value] = match row.get("cells") {
                Some(Value::Array(cells)) => cells,
                _ => &[],
            };
            let content: Vec<Value> = cells
                .iter()
                .enumerate()
                .map(|(column_index, cell)| {
                    create_table_cell_node(
                        Some(cell),
                        (row_index as f64) < header_row_count
                            || (column_index as f64) < header_column_count,
                        column_widths.get(column_index),
                        urls,
                    )
                })
                .collect();
            content
        })
        .filter(|content| !content.is_empty())
        .map(|content| json!({ "type": NODE_TABLE_ROW, "content": content }))
        .collect();
    if rows.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "type": NODE_TABLE, "content": rows })]
    }
}

fn non_empty_string_or_null(value: Option<&Value>) -> Value {
    match as_non_empty_string(value) {
        Some(text) => Value::String(text.to_string()),
        None => Value::Null,
    }
}

fn create_image_nodes(props: &Object, urls: &dyn SafeUrl) -> Vec<Value> {
    if !is_storable_rich_text_url(props.get("url"), urls) {
        return Vec::new();
    }
    let width = match as_js_number(props.get("previewWidth")) {
        Some(width) => js_number_value(width),
        None => Value::Null,
    };
    vec![json!({
        "type": NODE_IMAGE,
        "attrs": {
            "src": props["url"].clone(),
            "alt": non_empty_string_or_null(props.get("name")),
            "title": non_empty_string_or_null(props.get("caption")),
            "width": width,
        },
    })]
}

fn create_file_nodes(props: &Object, urls: &dyn SafeUrl) -> Vec<Value> {
    if !is_storable_rich_text_url(props.get("url"), urls) {
        return Vec::new();
    }
    vec![json!({
        "type": NODE_FILE,
        "attrs": { "url": props["url"].clone(), "name": non_empty_string_or_null(props.get("name")) },
    })]
}

fn convert_block_content(block: &Object, urls: &dyn SafeUrl) -> Vec<Value> {
    match block.get("type").and_then(Value::as_str) {
        Some("paragraph") => vec![create_paragraph_node(block, urls)],
        Some("heading") => vec![create_heading_node(block, urls)],
        Some("quote") => vec![json!({
            "type": NODE_BLOCKQUOTE,
            "content": [create_paragraph_node(block, urls)],
        })],
        Some("codeBlock") => vec![create_code_block_node(block, urls)],
        Some("divider") => vec![node_of_type(NODE_DIVIDER)],
        Some("table") => create_table_nodes(block.get("content"), urls),
        Some("image") => create_image_nodes(read_props(block), urls),
        Some("file") | Some("video") | Some("audio") => create_file_nodes(read_props(block), urls),
        _ => {
            if matches!(block.get("content"), None | Some(Value::Null)) {
                Vec::new()
            } else {
                vec![create_paragraph_node(block, urls)]
            }
        }
    }
}

/// `indentNode`: `attrs.indent = min(indent, 8)` on an indentable node (spread: an existing `indent` keeps its
/// key position, a new one goes last; a node without `attrs` gets them at the end).
fn indent_node(mut node: Value, indent: usize) -> Value {
    let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
    if indent == 0 || !RICH_TEXT_INDENTABLE_NODE_TYPES.contains(&node_type) {
        return node;
    }
    let level = js_number_value((indent as f64).min(RICH_TEXT_MAX_INDENT_LEVEL));
    if let Value::Object(map) = &mut node {
        let mut attrs = match map.get("attrs") {
            Some(Value::Object(attrs)) => attrs.clone(),
            _ => Object::new(),
        };
        attrs.insert("indent".into(), level);
        map.insert("attrs".into(), Value::Object(attrs));
    }
    node
}

/// `getToggleSummaryNode`.
fn get_toggle_summary_node(block: &Object, urls: &dyn SafeUrl) -> Option<Value> {
    match block.get("type").and_then(Value::as_str) {
        Some("toggleListItem") => Some(create_paragraph_node(block, urls)),
        Some("heading") if is_true(read_props(block).get("isToggleable")) => {
            Some(create_heading_node(block, urls))
        }
        _ => None,
    }
}

/// `getListNodeType`.
fn get_list_node_type(block_type: Option<&Value>) -> Option<&'static str> {
    match block_type.and_then(Value::as_str) {
        Some("bulletListItem") => Some(NODE_BULLET_LIST),
        Some("numberedListItem") => Some(NODE_ORDERED_LIST),
        Some("checkListItem") => Some(NODE_TASK_LIST),
        _ => None,
    }
}

/// `createListNode`: `start = max(trunc(start), 1)`, kept only on an ordered list and only when not 1.
fn create_list_node(list_node_type: &'static str, first_item_props: &Object) -> Value {
    let start = as_js_number(first_item_props.get("start"))
        .map(|start| start.trunc().max(1.0))
        .unwrap_or(1.0);
    if list_node_type == NODE_ORDERED_LIST && start != 1.0 {
        json!({ "type": list_node_type, "attrs": { "start": js_number_value(start) }, "content": [] })
    } else {
        json!({ "type": list_node_type, "content": [] })
    }
}

fn create_list_item_node(
    block: &Object,
    list_node_type: &'static str,
    urls: &dyn SafeUrl,
) -> Value {
    let mut content = vec![create_paragraph_node(block, urls)];
    content.extend(convert_blocks(block.get("children"), 0, urls));
    if list_node_type == NODE_TASK_LIST {
        json!({
            "type": NODE_TASK_ITEM,
            "attrs": { "checked": is_true(read_props(block).get("checked")) },
            "content": content,
        })
    } else {
        json!({ "type": NODE_LIST_ITEM, "content": content })
    }
}

/// `convertBlocks`: runs of list items of one kind share a list node (a numbered item with its own `start`
/// opens a new one); other blocks indent their children; toggles keep theirs inside.
fn convert_blocks(blocks: Option<&Value>, indent: usize, urls: &dyn SafeUrl) -> Vec<Value> {
    let mut nodes: Vec<Value> = Vec::new();
    // index into `nodes` of the list node that is still open (`currentListNode`)
    let mut current_list: Option<(usize, &'static str)> = None;

    for block in to_objects(blocks) {
        let Some(list_node_type) = get_list_node_type(block.get("type")) else {
            current_list = None;
            if let Some(summary) = get_toggle_summary_node(block, urls) {
                let id = non_empty_string_or_null(block.get("id"));
                let mut content = vec![summary];
                content.extend(convert_blocks(block.get("children"), 0, urls));
                nodes.push(indent_node(
                    json!({ "type": NODE_TOGGLE, "attrs": { "id": id }, "content": content }),
                    indent,
                ));
                continue;
            }
            nodes.extend(
                convert_block_content(block, urls)
                    .into_iter()
                    .map(|node| indent_node(node, indent)),
            );
            nodes.extend(convert_blocks(block.get("children"), indent + 1, urls));
            continue;
        };

        let props = read_props(block);
        let restarts_numbering =
            list_node_type == NODE_ORDERED_LIST && as_js_number(props.get("start")).is_some();
        if current_list.map(|(_, list_type)| list_type) != Some(list_node_type)
            || restarts_numbering
        {
            nodes.push(indent_node(create_list_node(list_node_type, props), indent));
            current_list = Some((nodes.len() - 1, list_node_type));
        }
        let item = create_list_item_node(block, list_node_type, urls);
        if let Some((index, _)) = current_list {
            if let Some(Value::Array(content)) = nodes
                .get_mut(index)
                .and_then(|node| node.get_mut("content"))
            {
                content.push(item);
            }
        }
    }
    nodes
}

/// `convertBlockNoteToRichTextDocument(serializedBlockNote)`: `None` (upstream `undefined`) when the string does
/// not parse (with `parseJson`) to an array.
pub fn convert_blocknote_to_rich_text_document(
    serialized_blocknote: &str,
    urls: &dyn SafeUrl,
) -> Option<Value> {
    let blocks = parse_json(serialized_blocknote)?;
    if !blocks.is_array() {
        return None;
    }
    let content = convert_blocks(Some(&blocks), 0, urls);
    let content = if content.is_empty() {
        vec![node_of_type(NODE_PARAGRAPH)]
    } else {
        content
    };
    Some(json!({
        "type": NODE_DOCUMENT,
        "attrs": { "schemaVersion": TIPTAP_DOCUMENT_SCHEMA_VERSION },
        "content": content,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text_document_schema::rich_text_document_schema_safe_parse;
    use crate::rich_text_support::oracle::RecordedSafeUrl;
    use crate::tail_support::golden;

    const GOLDEN: &str = include_str!("../../../contract/js-golden/tail-rich-text-blocknote.json");

    fn urls() -> RecordedSafeUrl {
        RecordedSafeUrl::from_rows(crate::rich_text_support::oracle::rows(GOLDEN).iter())
    }

    // ---- the spec's helpers (convert-blocknote-to-rich-text-document.test.ts) ----

    fn block(block_type: &str, content: Option<Value>, props: Value, children: Value) -> Value {
        let mut all_props = json!({ "textColor": "default", "backgroundColor": "default", "textAlignment": "left" });
        for (key, value) in props.as_object().unwrap() {
            all_props[key] = value.clone();
        }
        let mut block =
            json!({ "id": format!("{block_type}-id"), "type": block_type, "props": all_props });
        if let Some(content) = content {
            block["content"] = content;
        }
        block["children"] = children;
        block
    }

    fn b(block_type: &str, content: Value) -> Value {
        block(block_type, Some(content), json!({}), json!([]))
    }

    fn text(value: &str) -> Value {
        json!({ "type": "text", "text": value, "styles": {} })
    }

    fn styled(value: &str, styles: Value) -> Value {
        json!({ "type": "text", "text": value, "styles": styles })
    }

    /// `convert(blocks)`: the document must pass the schema; its content is returned.
    fn convert(blocks: Value) -> Value {
        let urls = urls();
        let document = convert_blocknote_to_rich_text_document(&blocks.to_string(), &urls);
        assert!(rich_text_document_schema_safe_parse(document.as_ref(), &urls).is_ok());
        document.unwrap()["content"].clone()
    }

    #[test]
    fn should_convert_headings_styled_text_and_a_run_of_bullet_items_into_one_list() {
        assert_eq!(
            convert(json!([
                block(
                    "heading",
                    Some(json!([text("Meeting")])),
                    json!({ "level": 2, "isToggleable": false }),
                    json!([])
                ),
                b(
                    "paragraph",
                    json!([text("Hello "), styled("world", json!({ "bold": true }))])
                ),
                b("bulletListItem", json!([text("Item one")])),
                b("bulletListItem", json!([text("Item two")])),
            ])),
            json!([
                { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Meeting" }] },
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Hello " },
                    { "type": "text", "text": "world", "marks": [{ "type": "bold" }] },
                ] },
                { "type": "bulletList", "content": [
                    { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Item one" }] }] },
                    { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Item two" }] }] },
                ] },
            ])
        );
    }

    #[test]
    fn should_stamp_the_schema_version_and_keep_an_empty_note_editable() {
        assert_eq!(
            convert_blocknote_to_rich_text_document("[]", &urls()),
            Some(
                json!({ "type": "doc", "attrs": { "schemaVersion": 1 }, "content": [{ "type": "paragraph" }] })
            )
        );
    }

    #[test]
    fn should_not_convert_a_value_that_is_not_a_blocknote_block_array() {
        assert_eq!(
            convert_blocknote_to_rich_text_document("not json", &urls()),
            None
        );
        assert_eq!(
            convert_blocknote_to_rich_text_document(
                &json!({ "type": "doc", "content": [] }).to_string(),
                &urls()
            ),
            None
        );
    }

    #[test]
    fn should_nest_the_children_of_a_list_item_and_indent_the_children_of_other_blocks() {
        let image = block(
            "image",
            None,
            json!({ "url": "https://twenty.com/a.png" }),
            json!([]),
        );
        assert_eq!(
            convert(json!([
                block(
                    "bulletListItem",
                    Some(json!([text("Parent")])),
                    json!({}),
                    json!([b("numberedListItem", json!([text("Child")]))])
                ),
                block(
                    "paragraph",
                    Some(json!([text("Intro")])),
                    json!({}),
                    json!([block(
                        "paragraph",
                        Some(json!([text("Indented")])),
                        json!({}),
                        json!([b("bulletListItem", json!([text("Deeper")])), image,])
                    ),])
                ),
            ])),
            json!([
                { "type": "bulletList", "content": [{ "type": "listItem", "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Parent" }] },
                    { "type": "orderedList", "content": [{ "type": "listItem", "content": [
                        { "type": "paragraph", "content": [{ "type": "text", "text": "Child" }] },
                    ] }] },
                ] }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "Intro" }] },
                { "type": "paragraph", "attrs": { "indent": 1 }, "content": [{ "type": "text", "text": "Indented" }] },
                { "type": "bulletList", "attrs": { "indent": 2 }, "content": [{ "type": "listItem", "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Deeper" }] },
                ] }] },
                { "type": "image", "attrs": { "src": "https://twenty.com/a.png", "alt": null, "title": null, "width": null } },
            ])
        );
    }

    #[test]
    fn should_restart_an_ordered_list_where_an_item_sets_its_start_number() {
        let lists = convert(json!([
            b("numberedListItem", json!([text("One")])),
            b("numberedListItem", json!([text("Two")])),
            block(
                "numberedListItem",
                Some(json!([text("Five")])),
                json!({ "start": 5 }),
                json!([])
            ),
        ]));
        let summary: Vec<(Value, Option<Value>, usize)> = lists
            .as_array()
            .unwrap()
            .iter()
            .map(|list| {
                (
                    list["type"].clone(),
                    list.get("attrs").cloned(),
                    list["content"].as_array().unwrap().len(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (json!("orderedList"), None, 2),
                (json!("orderedList"), Some(json!({ "start": 5 })), 1)
            ]
        );
    }

    #[test]
    fn should_convert_check_list_items_and_keep_toggle_list_items_and_toggle_headings_with_their_id_and_children(
    ) {
        assert_eq!(
            convert(json!([
                block(
                    "checkListItem",
                    Some(json!([text("Done")])),
                    json!({ "checked": true }),
                    json!([])
                ),
                block(
                    "checkListItem",
                    Some(json!([text("Todo")])),
                    json!({ "checked": false }),
                    json!([])
                ),
                block(
                    "toggleListItem",
                    Some(json!([text("Toggle")])),
                    json!({}),
                    json!([b("paragraph", json!([text("Hidden")]))])
                ),
                block(
                    "heading",
                    Some(json!([text("Section")])),
                    json!({ "level": 2, "isToggleable": true }),
                    json!([])
                ),
            ])),
            json!([
                { "type": "taskList", "content": [
                    { "type": "taskItem", "attrs": { "checked": true }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Done" }] }] },
                    { "type": "taskItem", "attrs": { "checked": false }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Todo" }] }] },
                ] },
                { "type": "toggle", "attrs": { "id": "toggleListItem-id" }, "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Toggle" }] },
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Hidden" }] },
                ] },
                { "type": "toggle", "attrs": { "id": "heading-id" }, "content": [
                    { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Section" }] },
                ] },
            ])
        );
    }

    #[test]
    fn should_convert_links_mentions_inline_code_and_line_breaks() {
        assert_eq!(
            convert(json!([b(
                "paragraph",
                json!([
                    { "type": "link", "href": "https://twenty.com", "content": [styled("Twenty", json!({ "italic": true, "code": true }))] },
                    text(" and "),
                    { "type": "mention", "props": {
                        "recordId": "20202020-0000-4000-8000-000000000001",
                        "objectMetadataId": "20202020-0000-4000-8000-000000000002",
                        "objectNameSingular": "person",
                        "label": "Ada Lovelace",
                        "imageUrl": "",
                    } },
                    styled("npm run\nnext line", json!({ "code": true })),
                ])
            )])),
            json!([{ "type": "paragraph", "content": [
                { "type": "text", "text": "Twenty", "marks": [{ "type": "italic" }, { "type": "link", "attrs": { "href": "https://twenty.com" } }] },
                { "type": "text", "text": " and " },
                { "type": "mentionTag", "attrs": {
                    "recordId": "20202020-0000-4000-8000-000000000001",
                    "objectNameSingular": "person",
                    "label": "Ada Lovelace",
                    "imageUrl": "",
                } },
                { "type": "text", "text": "npm run", "marks": [{ "type": "code" }] },
                { "type": "hardBreak" },
                { "type": "text", "text": "next line", "marks": [{ "type": "code" }] },
            ] }])
        );
    }

    #[test]
    fn should_keep_the_named_colors_blocknote_displays_and_drop_pasted_css_colors() {
        assert_eq!(
            convert(json!([
                block(
                    "paragraph",
                    Some(json!([
                        text("Inherits red"),
                        styled("Own highlight", json!({ "backgroundColor": "yellow" })),
                        styled("Pasted", json!({ "textColor": "rgb(0, 0, 0)" })),
                    ])),
                    json!({ "textColor": "red", "textAlignment": "center" }),
                    json!([])
                ),
                b(
                    "paragraph",
                    json!([styled("Plain", json!({ "textColor": "rgb(34, 34, 34)" }))])
                ),
            ])),
            json!([
                { "type": "paragraph", "attrs": { "textAlign": "center" }, "content": [
                    { "type": "text", "text": "Inherits red", "marks": [{ "type": "textStyle", "attrs": { "textColor": "red", "backgroundColor": null } }] },
                    { "type": "text", "text": "Own highlight", "marks": [{ "type": "textStyle", "attrs": { "textColor": "red", "backgroundColor": "yellow" } }] },
                    { "type": "text", "text": "Pasted", "marks": [{ "type": "textStyle", "attrs": { "textColor": "red", "backgroundColor": null } }] },
                ] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "Plain" }] },
            ])
        );
    }

    #[test]
    fn should_convert_quotes_code_blocks_dividers_and_keep_heading_levels_up_to_6() {
        assert_eq!(
            convert(json!([
                b("quote", json!([text("Quoted")])),
                block(
                    "codeBlock",
                    Some(json!([text("const a = 1;\nconst b = 2;")])),
                    json!({ "language": "typescript" }),
                    json!([])
                ),
                block("divider", None, json!({}), json!([])),
                block(
                    "heading",
                    Some(json!([text("Small title")])),
                    json!({ "level": 5 }),
                    json!([])
                ),
                block(
                    "heading",
                    Some(json!([text("Too deep")])),
                    json!({ "level": 9 }),
                    json!([])
                ),
            ])),
            json!([
                { "type": "blockquote", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Quoted" }] }] },
                { "type": "codeBlock", "attrs": { "language": "typescript" }, "content": [{ "type": "text", "text": "const a = 1;\nconst b = 2;" }] },
                { "type": "divider" },
                { "type": "heading", "attrs": { "level": 5 }, "content": [{ "type": "text", "text": "Small title" }] },
                { "type": "heading", "attrs": { "level": 6 }, "content": [{ "type": "text", "text": "Too deep" }] },
            ])
        );
    }

    #[test]
    fn should_convert_a_table_with_a_header_row_column_widths_and_legacy_cells() {
        assert_eq!(
            convert(json!([b(
                "table",
                json!({
                    "type": "tableContent",
                    "columnWidths": [120, null],
                    "headerRows": 1,
                    "rows": [
                        { "cells": [
                            { "type": "tableCell", "props": { "colspan": 1, "rowspan": 1 }, "content": [text("Name")] },
                            { "type": "tableCell", "props": { "colspan": 1, "rowspan": 1 }, "content": [text("Stage")] },
                        ] },
                        { "cells": [[text("Acme")], []] },
                    ],
                })
            )])),
            json!([{ "type": "table", "content": [
                { "type": "tableRow", "content": [
                    { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": [120] }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Name" }] }] },
                    { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Stage" }] }] },
                ] },
                { "type": "tableRow", "content": [
                    { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": [120] }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Acme" }] }] },
                    { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph" }] },
                ] },
            ] }])
        );
    }

    #[test]
    fn should_convert_images_files_and_videos_and_skip_blocks_still_waiting_for_an_upload() {
        let media = |block_type: &str, props: Value| block(block_type, None, props, json!([]));
        assert_eq!(
            convert(json!([
                media(
                    "image",
                    json!({ "url": "https://example.com/chart.png", "caption": "", "name": "chart.png", "previewWidth": 512, "showPreview": true })
                ),
                media(
                    "image",
                    json!({ "url": "https://example.com/team.png", "caption": "The team at the offsite", "name": "team.png" })
                ),
                media("image", json!({ "url": "", "name": "" })),
                media(
                    "file",
                    json!({ "url": "https://example.com/contract.pdf", "name": "contract.pdf" })
                ),
                media(
                    "video",
                    json!({ "url": "https://example.com/demo.mp4", "name": "" })
                ),
            ])),
            json!([
                { "type": "image", "attrs": { "src": "https://example.com/chart.png", "alt": "chart.png", "title": null, "width": 512 } },
                { "type": "image", "attrs": { "src": "https://example.com/team.png", "alt": "team.png", "title": "The team at the offsite", "width": null } },
                { "type": "file", "attrs": { "url": "https://example.com/contract.pdf", "name": "contract.pdf" } },
                { "type": "file", "attrs": { "url": "https://example.com/demo.mp4", "name": null } },
            ])
        );
    }

    #[test]
    fn should_only_produce_documents_the_rich_text_write_validator_accepts() {
        let long_url = format!("https://example.com/{}", "a".repeat(4_000));
        let media = |block_type: &str, props: Value| block(block_type, None, props, json!([]));
        let urls = urls();
        let document = convert_blocknote_to_rich_text_document(
            &json!([
                b("paragraph", json!([
                    { "type": "link", "href": "javascript:alert(1)", "content": [text("Unsafe")] },
                    { "type": "link", "href": long_url, "content": [text("Too long")] },
                    { "type": "link", "href": "/objects/people", "content": [text("Safe")] },
                ])),
                block("heading", Some(json!([text("Half level")])), json!({ "level": 2.5 }), json!([])),
                block("numberedListItem", Some(json!([text("Fractional")])), json!({ "start": 2.7 }), json!([])),
                block("numberedListItem", Some(json!([text("Negative")])), json!({ "start": -4 }), json!([])),
                media("image", json!({ "url": "javascript:alert(1)", "name": "x" })),
                media("image", json!({ "url": long_url, "name": "long.png" })),
                media("file", json!({ "url": "data:text/html,hi", "name": "evil" })),
                media("audio", json!({ "url": long_url, "name": "long.mp3" })),
            ])
            .to_string(),
            &urls,
        );
        assert!(rich_text_document_schema_safe_parse(document.as_ref(), &urls).is_ok());
        assert_eq!(
            document.unwrap()["content"],
            json!([
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Unsafe" },
                    { "type": "text", "text": "Too long" },
                    { "type": "text", "text": "Safe", "marks": [{ "type": "link", "attrs": { "href": "/objects/people" } }] },
                ] },
                { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Half level" }] },
                { "type": "orderedList", "attrs": { "start": 2 }, "content": [{ "type": "listItem", "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Fractional" }] },
                ] }] },
                { "type": "orderedList", "content": [{ "type": "listItem", "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Negative" }] },
                ] }] },
            ])
        );
    }

    // ---- golden replay ----

    #[test]
    fn golden_tail_rich_text_blocknote() {
        use crate::rich_text_document_schema::tests::{actual_issues, expected_issues};
        let rows = crate::rich_text_support::oracle::rows(GOLDEN);
        let mut replayed = 0;
        let mut schema_checked = 0;
        for (index, row) in rows.iter().enumerate() {
            let urls = RecordedSafeUrl::from_rows([row]);
            let input = row["input"].as_str().expect("string input");
            let document = convert_blocknote_to_rich_text_document(input, &urls);
            if golden::is_undefined(&row["output"]) {
                assert_eq!(document, None, "row {index}: {input}");
            } else {
                let document =
                    document.unwrap_or_else(|| panic!("row {index}: no document for {input}"));
                assert_eq!(document, row["output"], "row {index}: {input}");
                // serialised byte order too (key order is part of what upstream stores)
                assert_eq!(
                    document.to_string(),
                    row["output"].to_string(),
                    "row {index}: key order"
                );
                let verdict = rich_text_document_schema_safe_parse(Some(&document), &urls);
                assert_eq!(
                    verdict.is_ok(),
                    row["schema"]["success"].as_bool().unwrap(),
                    "row {index}"
                );
                assert_eq!(
                    actual_issues(&verdict),
                    expected_issues(&row["schema"]["issues"]),
                    "row {index}"
                );
                schema_checked += 1;
            }
            replayed += 1;
        }
        assert_eq!(replayed, 411);
        assert_eq!(schema_checked, 399);
    }

    #[test]
    fn deep_nesting_and_short_inputs_do_not_panic() {
        let urls = AllSafe;
        assert_eq!(convert_blocknote_to_rich_text_document("", &urls), None);
        assert_eq!(convert_blocknote_to_rich_text_document("[", &urls), None);
        let doc = convert_blocknote_to_rich_text_document(
            r#"[{"type":"table","content":{"rows":[{"cells":[]}]}}]"#,
            &urls,
        )
        .unwrap();
        assert_eq!(doc["content"], json!([{ "type": "paragraph" }]));
        let deep = (0..12).fold(
            json!([]),
            |children, _| json!([{ "type": "paragraph", "content": "x", "children": children }]),
        );
        let doc = convert_blocknote_to_rich_text_document(&deep.to_string(), &urls).unwrap();
        assert_eq!(doc["content"].as_array().unwrap().len(), 12);
        assert_eq!(doc["content"][11]["attrs"]["indent"], json!(8));
    }

    struct AllSafe;
    impl SafeUrl for AllSafe {
        fn is_safe_url(&self, _: &str) -> bool {
            true
        }
    }
}
