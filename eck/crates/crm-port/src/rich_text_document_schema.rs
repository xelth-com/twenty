//! `richTextDocumentSchema` of `packages/twenty-shared/src/utils/tiptap/rich-text-document-schema.ts` (part of
//! Q-040 `rich_text_blocknote`): the zod schema of a stored rich text document, ported as a validator function,
//! [`rich_text_document_schema_safe_parse`].
//!
//! zod itself is a library and is not reimplemented: the function walks upstream's schema, node type by node type,
//! and reports an issue at the place zod reports one. What is pinned (golden file `tail-rich-text-schema.json`,
//! produced by the real schema under zod 4.1.11 - upstream's lock file says 4.6.7, not installed) is accept /
//! reject and the issue PATHS, plus which issue is the `urlSchema` refine (`Dangerous URL protocol`, the one message
//! text a spec asserts). zod's other message texts and issue codes are NOT reproduced: [`SchemaIssueKind`] says
//! what failed, [`SchemaIssue::message`] gives a generic text. Where zod reports two issues at one path (an integer
//! outside the safe range AND above the maximum), this port reports one: the paths compare as a list with repeats
//! removed.
//!
//! zod behaviour this walk follows, each seen in the golden rows: a `discriminatedUnion` whose `type` matches no
//! option reports at `<path>.type`, a non-object at `<path>`; `z.int()` rejects a non-integer (one issue) and an
//! integer outside `Number.isSafeInteger` (+-9007199254740991 accepted); the `toggle` tuple validates its first item
//! even when absent (one issue at `content.0`, no length issue); the url refine runs after a failed `max(4000)`;
//! `looseObject` lets unknown keys through; arrays, null and scalars are not objects.

use crate::rich_text_support::{
    js_length, js_trim, SafeUrl, MARK_BOLD, MARK_CODE, MARK_ITALIC, MARK_LINK, MARK_STRIKE,
    MARK_TEXT_STYLE, MARK_UNDERLINE, NODE_BLOCKQUOTE, NODE_BULLET_LIST, NODE_CODE_BLOCK,
    NODE_DIVIDER, NODE_DOCUMENT, NODE_FILE, NODE_HARD_BREAK, NODE_HEADING, NODE_IMAGE,
    NODE_LIST_ITEM, NODE_MENTION_TAG, NODE_ORDERED_LIST, NODE_PARAGRAPH, NODE_TABLE,
    NODE_TABLE_CELL, NODE_TABLE_HEADER, NODE_TABLE_ROW, NODE_TASK_ITEM, NODE_TASK_LIST, NODE_TEXT,
    NODE_TOGGLE, RICH_TEXT_COLORS, RICH_TEXT_MAX_HEADING_LEVEL, RICH_TEXT_MAX_INDENT_LEVEL,
    RICH_TEXT_TEXT_ALIGNMENTS, RICH_TEXT_URL_MAX_LENGTH, TIPTAP_DOCUMENT_SCHEMA_VERSION,
};
use serde_json::{Map, Value};

/// One step of an issue path (zod's `PropertyKey[]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSegment {
    Key(&'static str),
    Index(usize),
}

/// What failed (zod's issue codes, coarsely).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaIssueKind {
    /// Wrong JSON type, missing required value, non-integer for `z.int()`.
    InvalidType,
    /// A literal or enum member that does not match.
    InvalidValue,
    /// A `discriminatedUnion` whose `type` matches no option.
    InvalidUnion,
    TooSmall,
    TooBig,
    /// The `urlSchema` refine: message `Dangerous URL protocol`.
    DangerousUrl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaIssue {
    pub path: Vec<PathSegment>,
    pub kind: SchemaIssueKind,
}

/// The refine message of `urlSchema` (`rich-text-document-schema.ts`, `{ message: 'Dangerous URL protocol' }`).
pub const DANGEROUS_URL_PROTOCOL: &str = "Dangerous URL protocol";

impl SchemaIssue {
    /// The refine's own text for [`SchemaIssueKind::DangerousUrl`]; a generic text otherwise (zod's default
    /// messages are library text and are not reproduced).
    pub fn message(&self) -> &'static str {
        match self.kind {
            SchemaIssueKind::DangerousUrl => DANGEROUS_URL_PROTOCOL,
            _ => "Invalid input",
        }
    }

    /// zod's `toDotPath` (`node_modules/zod/v4/core/errors.js` line 160) for the keys this schema has (all
    /// identifiers) and indexes: `content[0].attrs.src`.
    pub fn dot_path(&self) -> String {
        let mut out = String::new();
        for segment in &self.path {
            match segment {
                PathSegment::Index(index) => out.push_str(&format!("[{index}]")),
                PathSegment::Key(key) => {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(key);
                }
            }
        }
        out
    }
}

/// `z.prettifyError(error)` (`node_modules/zod/v4/core/errors.js` line 178) over this port's issues: sorted by path
/// length (stable), `✖ <message>` and, for a non-empty path, `  → at <dot path>`, joined by newlines. The message
/// lines carry this port's texts (see [`SchemaIssue::message`]): only the `Dangerous URL protocol` lines and the
/// `→ at` lines are upstream's.
pub fn prettify_schema_issues(issues: &[SchemaIssue]) -> String {
    let mut sorted: Vec<&SchemaIssue> = issues.iter().collect();
    sorted.sort_by_key(|issue| issue.path.len());
    let mut lines = Vec::new();
    for issue in sorted {
        lines.push(format!("✖ {}", issue.message()));
        if !issue.path.is_empty() {
            lines.push(format!("  → at {}", issue.dot_path()));
        }
    }
    lines.join("\n")
}

/// `richTextDocumentSchema.safeParse(value).success`, with the issues on failure. `None` is `undefined`.
pub fn rich_text_document_schema_safe_parse(
    value: Option<&Value>,
    urls: &dyn SafeUrl,
) -> Result<(), Vec<SchemaIssue>> {
    let mut walker = Walker {
        urls,
        path: Vec::new(),
        issues: Vec::new(),
    };
    walker.document(value);
    if walker.issues.is_empty() {
        Ok(())
    } else {
        Err(walker.issues)
    }
}

const BLOCK_NODE_TYPES: [&str; 12] = [
    NODE_PARAGRAPH,
    NODE_HEADING,
    NODE_BULLET_LIST,
    NODE_ORDERED_LIST,
    NODE_TASK_LIST,
    NODE_BLOCKQUOTE,
    NODE_TOGGLE,
    NODE_CODE_BLOCK,
    NODE_DIVIDER,
    NODE_IMAGE,
    NODE_FILE,
    NODE_TABLE,
];
const INLINE_NODE_TYPES: [&str; 3] = [NODE_TEXT, NODE_HARD_BREAK, NODE_MENTION_TAG];
const MARK_TYPES: [&str; 7] = [
    MARK_BOLD,
    MARK_ITALIC,
    MARK_UNDERLINE,
    MARK_STRIKE,
    MARK_CODE,
    MARK_LINK,
    MARK_TEXT_STYLE,
];
const TOGGLE_SUMMARY_TYPES: [&str; 2] = [NODE_PARAGRAPH, NODE_HEADING];
const TABLE_CELL_TYPES: [&str; 2] = [NODE_TABLE_CELL, NODE_TABLE_HEADER];

/// `.optional()` / `.nullable()` wrappers of a member.
#[derive(Clone, Copy)]
struct Presence {
    optional: bool,
    nullable: bool,
}
const REQUIRED: Presence = Presence {
    optional: false,
    nullable: false,
};
const OPTIONAL: Presence = Presence {
    optional: true,
    nullable: false,
};
const NULLABLE: Presence = Presence {
    optional: false,
    nullable: true,
};
const NULLISH: Presence = Presence {
    optional: true,
    nullable: true,
};

struct Walker<'a> {
    urls: &'a dyn SafeUrl,
    path: Vec<PathSegment>,
    issues: Vec<SchemaIssue>,
}

impl<'a> Walker<'a> {
    fn issue(&mut self, kind: SchemaIssueKind) {
        let issue = SchemaIssue {
            path: self.path.clone(),
            kind,
        };
        if self.issues.last() != Some(&issue) {
            self.issues.push(issue);
        }
    }

    fn issue_at(&mut self, key: &'static str, kind: SchemaIssueKind) {
        self.path.push(PathSegment::Key(key));
        self.issue(kind);
        self.path.pop();
    }

    /// A member `key` of an object, with its wrappers; `check` runs on a present, non-accepted-null value.
    fn member(
        &mut self,
        object: &Map<String, Value>,
        key: &'static str,
        presence: Presence,
        check: impl FnOnce(&mut Self, &Value),
    ) {
        self.path.push(PathSegment::Key(key));
        match object.get(key) {
            None if presence.optional => {}
            None => self.issue(SchemaIssueKind::InvalidType),
            Some(Value::Null) if presence.nullable => {}
            Some(value) => check(self, value),
        }
        self.path.pop();
    }

    /// `z.looseObject(...)`: `check` reads the members of an object.
    fn object(&mut self, value: &Value, check: impl FnOnce(&mut Self, &Map<String, Value>)) {
        match value {
            Value::Object(map) => check(self, map),
            _ => self.issue(SchemaIssueKind::InvalidType),
        }
    }

    /// `z.array(item).min(min)`.
    fn array(&mut self, value: &Value, min: usize, mut item: impl FnMut(&mut Self, &Value)) {
        match value {
            Value::Array(items) => {
                for (index, element) in items.iter().enumerate() {
                    self.path.push(PathSegment::Index(index));
                    item(self, element);
                    self.path.pop();
                }
                if items.len() < min {
                    self.issue(SchemaIssueKind::TooSmall);
                }
            }
            _ => self.issue(SchemaIssueKind::InvalidType),
        }
    }

    fn string(&mut self, value: &Value) {
        if !value.is_string() {
            self.issue(SchemaIssueKind::InvalidType);
        }
    }

    fn non_empty_string(&mut self, value: &Value) {
        match value {
            Value::String(text) if text.is_empty() => self.issue(SchemaIssueKind::TooSmall),
            Value::String(_) => {}
            _ => self.issue(SchemaIssueKind::InvalidType),
        }
    }

    fn boolean(&mut self, value: &Value) {
        if !value.is_boolean() {
            self.issue(SchemaIssueKind::InvalidType);
        }
    }

    fn number(&mut self, value: &Value) {
        if !value.is_number() {
            self.issue(SchemaIssueKind::InvalidType);
        }
    }

    /// `z.int().min(min).max(max)`: a number, integral (else one issue, nothing more), within
    /// `Number.isSafeInteger`, then the bounds.
    fn int(&mut self, value: &Value, min: Option<f64>, max: Option<f64>) {
        let Some(number) = value.as_f64() else {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        };
        if number.fract() != 0.0 {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        }
        const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
        if number > MAX_SAFE_INTEGER {
            self.issue(SchemaIssueKind::TooBig);
        }
        if number < -MAX_SAFE_INTEGER {
            self.issue(SchemaIssueKind::TooSmall);
        }
        if min.is_some_and(|min| number < min) {
            self.issue(SchemaIssueKind::TooSmall);
        }
        if max.is_some_and(|max| number > max) {
            self.issue(SchemaIssueKind::TooBig);
        }
    }

    fn one_of(&mut self, value: &Value, allowed: &[&str]) {
        match value {
            Value::String(text) if allowed.contains(&text.as_str()) => {}
            _ => self.issue(SchemaIssueKind::InvalidValue),
        }
    }

    fn literal(&mut self, value: &Value, expected: &str) {
        if value.as_str() != Some(expected) {
            self.issue(SchemaIssueKind::InvalidValue);
        }
    }

    /// `urlSchema`: a string, at most 4000 UTF-16 units, and (refine, run even after a failed max) blank after
    /// `trim()` or safe after `trim()`.
    fn url(&mut self, value: &Value) {
        let Value::String(url) = value else {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        };
        if js_length(url) > RICH_TEXT_URL_MAX_LENGTH {
            self.issue(SchemaIssueKind::TooBig);
        }
        let trimmed = js_trim(url);
        if !trimmed.is_empty() && !self.urls.is_safe_url(trimmed) {
            self.issue(SchemaIssueKind::DangerousUrl);
        }
    }

    /// `z.discriminatedUnion('type', options)`: the option's checks for a matching `type`.
    fn union(
        &mut self,
        value: &Value,
        allowed: &[&str],
        check: impl FnOnce(&mut Self, &str, &Map<String, Value>),
    ) {
        let Value::Object(map) = value else {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        };
        match map.get("type").and_then(Value::as_str) {
            Some(node_type) if allowed.contains(&node_type) => check(self, node_type, map),
            _ => self.issue_at("type", SchemaIssueKind::InvalidUnion),
        }
    }

    // ---- the schema ----------------------------------------------------------------------------------------

    fn document(&mut self, value: Option<&Value>) {
        let Some(value) = value else {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        };
        self.object(value, |s, map| {
            s.member(map, "type", REQUIRED, |s, v| s.literal(v, NODE_DOCUMENT));
            s.member(map, "attrs", OPTIONAL, |s, v| {
                s.object(v, |s, attrs| {
                    s.member(attrs, "schemaVersion", OPTIONAL, |s, v| {
                        if v.as_f64() != Some(TIPTAP_DOCUMENT_SCHEMA_VERSION as f64) {
                            s.issue(SchemaIssueKind::InvalidValue);
                        }
                    })
                })
            });
            s.member(map, "content", OPTIONAL, |s, v| s.block_content(v, 0));
        });
    }

    fn block_content(&mut self, value: &Value, min: usize) {
        self.array(value, min, |s, item| s.block_node(item));
    }

    fn block_node(&mut self, value: &Value) {
        self.union(value, &BLOCK_NODE_TYPES, |s, node_type, map| {
            s.block_node_of_type(node_type, map)
        });
    }

    fn indent(&mut self, map: &Map<String, Value>) {
        self.member(map, "indent", NULLISH, |s, v| {
            s.int(v, Some(0.0), Some(RICH_TEXT_MAX_INDENT_LEVEL))
        });
    }

    fn text_align(&mut self, map: &Map<String, Value>) {
        self.member(map, "textAlign", NULLISH, |s, v| {
            s.one_of(v, &RICH_TEXT_TEXT_ALIGNMENTS)
        });
    }

    /// `indentAttributesSchema` (optional `{ indent }`).
    fn indent_attributes(&mut self, map: &Map<String, Value>) {
        self.member(map, "attrs", OPTIONAL, |s, v| {
            s.object(v, |s, attrs| s.indent(attrs))
        });
    }

    fn inline_content(&mut self, map: &Map<String, Value>) {
        self.member(map, "content", OPTIONAL, |s, v| {
            s.array(v, 0, |s, item| s.inline_node(item))
        });
    }

    fn block_node_of_type(&mut self, node_type: &str, map: &Map<String, Value>) {
        match node_type {
            NODE_PARAGRAPH => self.paragraph(map),
            NODE_HEADING => self.heading(map),
            NODE_BULLET_LIST | NODE_TASK_LIST => {
                self.indent_attributes(map);
                let item_type = if node_type == NODE_BULLET_LIST {
                    NODE_LIST_ITEM
                } else {
                    NODE_TASK_ITEM
                };
                self.member(map, "content", REQUIRED, |s, v| {
                    s.array(v, 1, |s, item| s.list_item(item, item_type))
                });
            }
            NODE_ORDERED_LIST => {
                self.member(map, "attrs", OPTIONAL, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "start", OPTIONAL, |s, v| s.int(v, None, None));
                        s.indent(attrs);
                    })
                });
                self.member(map, "content", REQUIRED, |s, v| {
                    s.array(v, 1, |s, item| s.list_item(item, NODE_LIST_ITEM))
                });
            }
            NODE_BLOCKQUOTE => {
                self.indent_attributes(map);
                self.member(map, "content", REQUIRED, |s, v| s.block_content(v, 1));
            }
            NODE_TOGGLE => {
                self.member(map, "attrs", OPTIONAL, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "id", NULLISH, |s, v| s.string(v));
                        s.indent(attrs);
                    })
                });
                self.member(map, "content", REQUIRED, |s, v| s.toggle_content(v));
            }
            NODE_CODE_BLOCK => {
                self.member(map, "attrs", OPTIONAL, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "language", NULLABLE, |s, v| s.string(v));
                        s.indent(attrs);
                    })
                });
                self.member(map, "content", OPTIONAL, |s, v| {
                    s.array(v, 0, |s, item| {
                        s.object(item, |s, text| {
                            s.member(text, "type", REQUIRED, |s, v| s.literal(v, NODE_TEXT));
                            s.member(text, "text", REQUIRED, |s, v| s.non_empty_string(v));
                        })
                    })
                });
            }
            NODE_DIVIDER => {}
            NODE_IMAGE => {
                self.member(map, "attrs", REQUIRED, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "src", REQUIRED, |s, v| s.url(v));
                        s.member(attrs, "href", NULLISH, |s, v| s.url(v));
                        s.member(attrs, "alt", NULLISH, |s, v| s.string(v));
                        s.member(attrs, "width", NULLISH, |s, v| {
                            if !(v.is_string() || v.is_number()) {
                                s.issue(SchemaIssueKind::InvalidUnion);
                            }
                        });
                    })
                });
            }
            NODE_FILE => {
                self.member(map, "attrs", REQUIRED, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "url", REQUIRED, |s, v| s.url(v));
                        s.member(attrs, "name", NULLISH, |s, v| s.string(v));
                    })
                });
            }
            NODE_TABLE => {
                self.member(map, "content", REQUIRED, |s, v| {
                    s.array(v, 1, |s, row| {
                        s.object(row, |s, row| {
                            s.member(row, "type", REQUIRED, |s, v| s.literal(v, NODE_TABLE_ROW));
                            s.member(row, "content", REQUIRED, |s, v| {
                                s.array(v, 1, |s, cell| s.table_cell(cell))
                            });
                        })
                    })
                });
            }
            _ => {}
        }
    }

    fn paragraph(&mut self, map: &Map<String, Value>) {
        self.member(map, "attrs", OPTIONAL, |s, v| {
            s.object(v, |s, attrs| {
                s.text_align(attrs);
                s.indent(attrs);
            })
        });
        self.inline_content(map);
    }

    fn heading(&mut self, map: &Map<String, Value>) {
        self.member(map, "attrs", REQUIRED, |s, v| {
            s.object(v, |s, attrs| {
                s.member(attrs, "level", REQUIRED, |s, v| {
                    s.int(v, Some(1.0), Some(RICH_TEXT_MAX_HEADING_LEVEL))
                });
                s.text_align(attrs);
                s.indent(attrs);
            })
        });
        self.inline_content(map);
    }

    fn list_item(&mut self, value: &Value, item_type: &'static str) {
        self.object(value, |s, item| {
            s.member(item, "type", REQUIRED, |s, v| s.literal(v, item_type));
            if item_type == NODE_TASK_ITEM {
                s.member(item, "attrs", REQUIRED, |s, v| {
                    s.object(v, |s, attrs| {
                        s.member(attrs, "checked", REQUIRED, |s, v| s.boolean(v))
                    })
                });
            }
            s.member(item, "content", REQUIRED, |s, v| s.block_content(v, 1));
        });
    }

    /// `z.tuple([paragraph | heading], blockNode)`.
    fn toggle_content(&mut self, value: &Value) {
        let Value::Array(items) = value else {
            self.issue(SchemaIssueKind::InvalidType);
            return;
        };
        self.path.push(PathSegment::Index(0));
        match items.first() {
            None => self.issue(SchemaIssueKind::InvalidType),
            Some(first) => self.union(first, &TOGGLE_SUMMARY_TYPES, |s, node_type, map| {
                if node_type == NODE_PARAGRAPH {
                    s.paragraph(map)
                } else {
                    s.heading(map)
                }
            }),
        }
        self.path.pop();
        for (index, item) in items.iter().enumerate().skip(1) {
            self.path.push(PathSegment::Index(index));
            self.block_node(item);
            self.path.pop();
        }
    }

    fn table_cell(&mut self, value: &Value) {
        self.union(value, &TABLE_CELL_TYPES, |s, _, map| {
            s.member(map, "attrs", OPTIONAL, |s, v| {
                s.object(v, |s, attrs| {
                    s.member(attrs, "colspan", OPTIONAL, |s, v| s.int(v, Some(1.0), None));
                    s.member(attrs, "rowspan", OPTIONAL, |s, v| s.int(v, Some(1.0), None));
                    s.member(attrs, "colwidth", NULLISH, |s, v| {
                        s.array(v, 0, |s, width| s.number(width))
                    });
                })
            });
            s.member(map, "content", REQUIRED, |s, v| s.block_content(v, 1));
        });
    }

    fn inline_node(&mut self, value: &Value) {
        self.union(
            value,
            &INLINE_NODE_TYPES,
            |s, node_type, map| match node_type {
                NODE_TEXT => {
                    s.member(map, "text", REQUIRED, |s, v| s.non_empty_string(v));
                    s.member(map, "marks", OPTIONAL, |s, v| {
                        s.array(v, 0, |s, mark| s.mark(mark))
                    });
                }
                NODE_MENTION_TAG => {
                    s.member(map, "attrs", REQUIRED, |s, v| {
                        s.object(v, |s, attrs| {
                            s.member(attrs, "recordId", NULLABLE, |s, v| s.string(v));
                            s.member(attrs, "objectNameSingular", NULLABLE, |s, v| s.string(v));
                            s.member(attrs, "label", NULLISH, |s, v| s.string(v));
                            s.member(attrs, "imageUrl", NULLISH, |s, v| s.string(v));
                        })
                    });
                }
                _ => {}
            },
        );
    }

    fn mark(&mut self, value: &Value) {
        self.union(value, &MARK_TYPES, |s, mark_type, map| match mark_type {
            MARK_LINK => s.member(map, "attrs", REQUIRED, |s, v| {
                s.object(v, |s, attrs| {
                    s.member(attrs, "href", REQUIRED, |s, v| s.url(v))
                })
            }),
            MARK_TEXT_STYLE => s.member(map, "attrs", REQUIRED, |s, v| {
                s.object(v, |s, attrs| {
                    s.member(attrs, "textColor", NULLISH, |s, v| {
                        s.one_of(v, &RICH_TEXT_COLORS)
                    });
                    s.member(attrs, "backgroundColor", NULLISH, |s, v| {
                        s.one_of(v, &RICH_TEXT_COLORS)
                    });
                })
            }),
            _ => {}
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::rich_text_support::oracle::RecordedSafeUrl;

    fn path_of(value: &Value) -> Vec<PathSegment> {
        // golden paths hold this schema's keys; map them to the static keys of the port
        const KEYS: [&str; 22] = [
            "type",
            "attrs",
            "content",
            "text",
            "marks",
            "schemaVersion",
            "level",
            "textAlign",
            "indent",
            "start",
            "checked",
            "id",
            "language",
            "src",
            "href",
            "alt",
            "width",
            "url",
            "name",
            "colspan",
            "rowspan",
            "colwidth",
        ];
        const MORE: [&str; 6] = [
            "recordId",
            "objectNameSingular",
            "label",
            "imageUrl",
            "textColor",
            "backgroundColor",
        ];
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|segment| match segment {
                Value::Number(n) => PathSegment::Index(n.as_u64().unwrap() as usize),
                Value::String(key) => PathSegment::Key(
                    KEYS.iter()
                        .chain(MORE.iter())
                        .find(|k| **k == key.as_str())
                        .unwrap_or_else(|| panic!("unknown key {key}")),
                ),
                other => panic!("bad path segment {other}"),
            })
            .collect()
    }

    /// The golden issues as (path, is-refine) with consecutive repeats removed.
    pub(crate) fn expected_issues(issues: &Value) -> Vec<(Vec<PathSegment>, bool)> {
        let mut out: Vec<(Vec<PathSegment>, bool)> = Vec::new();
        for issue in issues.as_array().unwrap() {
            let entry = (path_of(&issue["path"]), issue["custom"].as_bool().unwrap());
            if out.last() != Some(&entry) {
                out.push(entry);
            }
        }
        out
    }

    pub(crate) fn actual_issues(
        result: &Result<(), Vec<SchemaIssue>>,
    ) -> Vec<(Vec<PathSegment>, bool)> {
        let mut out: Vec<(Vec<PathSegment>, bool)> = Vec::new();
        if let Err(issues) = result {
            for issue in issues {
                let entry = (
                    issue.path.clone(),
                    issue.kind == SchemaIssueKind::DangerousUrl,
                );
                if out.last() != Some(&entry) {
                    out.push(entry);
                }
            }
        }
        out
    }

    #[test]
    fn golden_tail_rich_text_schema() {
        let rows = crate::rich_text_support::oracle::rows(include_str!(
            "../../../contract/js-golden/tail-rich-text-schema.json"
        ));
        let mut replayed = 0;
        for (index, row) in rows.iter().enumerate() {
            let urls = RecordedSafeUrl::from_rows([row]);
            let result = rich_text_document_schema_safe_parse(Some(&row["input"]), &urls);
            let success = row["output"]["success"].as_bool().unwrap();
            assert_eq!(result.is_ok(), success, "row {index}: {}", row["input"]);
            assert_eq!(
                actual_issues(&result),
                expected_issues(&row["output"]["issues"]),
                "row {index}: {}",
                row["input"]
            );
            replayed += 1;
        }
        assert_eq!(replayed, 710);
    }

    struct AllSafe;
    impl SafeUrl for AllSafe {
        fn is_safe_url(&self, _: &str) -> bool {
            true
        }
    }

    #[test]
    fn undefined_is_not_a_document() {
        let issues = rich_text_document_schema_safe_parse(None, &AllSafe).unwrap_err();
        assert_eq!(issues.len(), 1);
        assert!(issues[0].path.is_empty());
    }

    #[test]
    fn prettify_sorts_by_path_length_and_names_the_refine() {
        let issues = vec![
            SchemaIssue {
                path: vec![
                    PathSegment::Key("content"),
                    PathSegment::Index(0),
                    PathSegment::Key("attrs"),
                    PathSegment::Key("src"),
                ],
                kind: SchemaIssueKind::DangerousUrl,
            },
            SchemaIssue {
                path: vec![
                    PathSegment::Key("content"),
                    PathSegment::Index(1),
                    PathSegment::Key("type"),
                ],
                kind: SchemaIssueKind::InvalidUnion,
            },
        ];
        // the line layout and the `→ at` paths of upstream's text (probe of z.prettifyError, zod 4.1.11)
        assert_eq!(
            prettify_schema_issues(&issues),
            "✖ Invalid input\n  → at content[1].type\n✖ Dangerous URL protocol\n  → at content[0].attrs.src"
        );
    }
}
