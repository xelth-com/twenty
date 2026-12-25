//! The stored state in the locales of the reference (WP-083).
//!
//! The state is stored once, in English. For each other locale the store holds a [`LocaleTexts`]: only the texts the reference shows
//! differently there, by entity and field, each with the English text it stands for. The reader puts them in while it walks the state,
//! so everything else of an answer (ids, order, values, and whatever a write changed since the import) is the state's own.
//!
//! What a **write** gives a view is not in the import. The reference translates the name a client gave by its own catalog, as it does the
//! names it ships ([`Catalog::view_name`]); the views named since the import are listed in the state ([`crate::viewstate::ViewState::named`]).
//!
//! A text that the import could not see in a locale, and a name no run showed under a locale, are refused by name.
//! `docs/upstream/27-locales-observed.md` has the rules and `docs/notes/locales.md` why the form is this one.

use std::collections::{BTreeMap, BTreeSet};

use crm_views::rows::{Kind, Row};
use serde_json::{json, Value};

use crate::config::Config;
use crate::edit::{Shown, StateEdit};
use crate::navigation;
use crate::norm::State;
use crate::{Refusal, StateError};

/// The format of a stored [`LocaleTexts`]. Its own number: a store without locales stays a store of `STATE_FORMAT`.
pub const LOCALE_FORMAT: u64 = 1;

/// (type name, id) -> field -> text, `None` for a null: what one pass over the API showed of the fields the reference translates.
pub type SeenTexts = BTreeMap<(String, String), BTreeMap<String, Option<String>>>;

/// The texts of one locale that differ from the English ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocaleTexts {
    pub locale: String,
    /// (English, translated), each pair once.
    pairs: Vec<(String, String)>,
    /// type -> id -> field -> index into `pairs`.
    at: BTreeMap<String, BTreeMap<String, BTreeMap<String, usize>>>,
    /// type -> id -> fields that English has and the pass in this locale did not see.
    unseen: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl LocaleTexts {
    /// What `there` (the pass in `locale`) shows differently from `english`.
    pub fn from_passes(locale: &str, english: &SeenTexts, there: &SeenTexts) -> LocaleTexts {
        let mut out = LocaleTexts {
            locale: locale.to_string(),
            ..LocaleTexts::default()
        };
        let mut index: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for ((type_name, id), fields) in english {
            for (field, text) in fields {
                let Some(text) = text.as_deref().filter(|t| !t.is_empty()) else {
                    continue;
                };
                let seen = there
                    .get(&(type_name.clone(), id.clone()))
                    .and_then(|f| f.get(field))
                    .and_then(Option::as_deref);
                match seen {
                    Some(shown) if shown == text => {}
                    Some(shown) => {
                        let next = out.pairs.len();
                        let pair = *index.entry((text, shown)).or_insert(next);
                        if pair == next {
                            out.pairs.push((text.to_string(), shown.to_string()));
                        }
                        out.at
                            .entry(type_name.clone())
                            .or_default()
                            .entry(id.clone())
                            .or_default()
                            .insert(field.clone(), pair);
                    }
                    None => {
                        out.unseen
                            .entry(type_name.clone())
                            .or_default()
                            .entry(id.clone())
                            .or_default()
                            .insert(field.clone());
                    }
                }
            }
        }
        out
    }

    /// The number of translated fields, and of fields that were not seen.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.at
                .values()
                .flat_map(|t| t.values())
                .map(|f| f.len())
                .sum(),
            self.unseen
                .values()
                .flat_map(|t| t.values())
                .map(|f| f.len())
                .sum(),
        )
    }

    /// The text of `field` of an entity whose English text is `english`: translated, or the English one. A text that is not the one the
    /// translation stands for, and one the import did not see, is an `Err` that says so.
    pub fn text<'a>(
        &'a self,
        type_name: &str,
        id: &str,
        field: &str,
        english: &'a str,
    ) -> Result<&'a str, Refusal> {
        let refused = |why: &str| {
            Err(Refusal::new(
                "locale",
                format!(
                    "{type_name}.{field} of {id} {why} in the locale {}",
                    self.locale
                ),
            ))
        };
        if english.is_empty() {
            return Ok(english);
        }
        if let Some((from, to)) = self.pair(type_name, id, field) {
            if from != english {
                return refused("changed after it was imported");
            }
            return Ok(to);
        }
        if self
            .unseen
            .get(type_name)
            .and_then(|t| t.get(id))
            .is_some_and(|f| f.contains(field))
        {
            return refused("was not imported");
        }
        Ok(english)
    }

    /// The texts after an edit of `before`. A translated text that is new or another than before needs a word on what it reads here
    /// ([`StateEdit::texts`]); without one the edit is an error.
    pub fn edited(
        &self,
        config: &Config,
        before: &State,
        edit: &StateEdit,
    ) -> Result<LocaleTexts, StateError> {
        let said: BTreeMap<(&str, &str, &str), &Shown> = edit
            .texts
            .iter()
            .map(|t| {
                let of = (t.type_name.as_str(), t.id.as_str(), t.field.as_str());
                (of, &t.shown)
            })
            .collect();
        let mut next = self.clone();
        for key in &edit.remove_entities {
            if let Some(ids) = next.at.get_mut(&key.type_name) {
                ids.remove(&key.id);
            }
            if let Some(ids) = next.unseen.get_mut(&key.type_name) {
                ids.remove(&key.id);
            }
        }
        for (key, doc) in &edit.put_entities {
            let (type_name, id) = (key.type_name.as_str(), key.id.as_str());
            let old = before.entity(type_name, id);
            for (field, value) in doc {
                if !config.is_translated(type_name, field) {
                    continue;
                }
                let english = value.as_str().filter(|text| !text.is_empty());
                let said = said.get(&(type_name, id, field.as_str()));
                if said.is_none() && old.and_then(|old| old.get(field)) == Some(value) {
                    continue;
                }
                next.forget(type_name, id, field);
                let Some(english) = english else { continue };
                match said {
                    Some(Shown::AsWritten) => {}
                    Some(Shown::NotKnown) => {
                        let ids = next.unseen.entry(type_name.into()).or_default();
                        ids.entry(id.into()).or_default().insert(field.clone());
                    }
                    Some(Shown::In(by_locale)) if by_locale.contains_key(&self.locale) => {
                        let shown = &by_locale[&self.locale];
                        if shown != english {
                            let pair = next.pair_of(english, shown);
                            let ids = next.at.entry(type_name.into()).or_default();
                            ids.entry(id.into())
                                .or_default()
                                .insert(field.clone(), pair);
                        }
                    }
                    _ => {
                        return Err(StateError::Stored(format!(
                        "edit: nobody says what {type_name}.{field} of {id} reads in the locale {}",
                        self.locale
                    )))
                    }
                }
            }
        }
        next.leave_out_unused();
        Ok(next)
    }

    fn forget(&mut self, type_name: &str, id: &str, field: &str) {
        if let Some(fields) = self.at.get_mut(type_name).and_then(|ids| ids.get_mut(id)) {
            fields.remove(field);
        }
        let unseen = self.unseen.get_mut(type_name);
        if let Some(fields) = unseen.and_then(|ids| ids.get_mut(id)) {
            fields.remove(field);
        }
    }

    fn pair_of(&mut self, english: &str, shown: &str) -> usize {
        let held = self
            .pairs
            .iter()
            .position(|(from, to)| from == english && to == shown);
        held.unwrap_or_else(|| {
            self.pairs.push((english.to_string(), shown.to_string()));
            self.pairs.len() - 1
        })
    }

    fn leave_out_unused(&mut self) {
        for ids in self.at.values_mut() {
            ids.retain(|_, fields| !fields.is_empty());
        }
        self.at.retain(|_, ids| !ids.is_empty());
        for ids in self.unseen.values_mut() {
            ids.retain(|_, fields| !fields.is_empty());
        }
        self.unseen.retain(|_, ids| !ids.is_empty());
        let held = std::mem::take(&mut self.pairs);
        let mut places: BTreeMap<usize, usize> = BTreeMap::new();
        let ids = self.at.values_mut().flat_map(BTreeMap::values_mut);
        for pair in ids.flat_map(BTreeMap::values_mut) {
            let next = places.len();
            let place = *places.entry(*pair).or_insert(next);
            if place == next {
                self.pairs.push(held[*pair].clone());
            }
            *pair = place;
        }
    }

    /// The English text and the translated one, where the import showed two.
    fn pair(&self, type_name: &str, id: &str, field: &str) -> Option<&(String, String)> {
        let pair = self.at.get(type_name)?.get(id)?.get(field)?;
        Some(&self.pairs[*pair])
    }

    /// The JSON text the store keeps.
    pub fn to_text(&self) -> String {
        json!({
            "format": LOCALE_FORMAT,
            "texts": self.pairs.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
            "at": self.at,
            "unseen": self.unseen,
        })
        .to_string()
    }

    /// The inverse of [`LocaleTexts::to_text`].
    pub fn from_text(locale: &str, text: &str) -> Result<LocaleTexts, StateError> {
        let bad = |what: &str| StateError::Stored(format!("the locale {locale}: {what}"));
        let v: Value = serde_json::from_str(text).map_err(|e| bad(&e.to_string()))?;
        if v.get("format").and_then(Value::as_u64) != Some(LOCALE_FORMAT) {
            return Err(bad(&format!(
                "its texts are of format {}, this build reads format {LOCALE_FORMAT}: import the state again",
                v.get("format").unwrap_or(&Value::Null)
            )));
        }
        let pairs = v
            .get("texts")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("no list `texts`"))?
            .iter()
            .map(|p| match p.as_array().map(Vec::as_slice) {
                Some([Value::String(a), Value::String(b)]) => Ok((a.clone(), b.clone())),
                _ => Err(bad("a text is not [English, translated]")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let part = |name: &str| {
            v.get(name)
                .cloned()
                .ok_or_else(|| bad(&format!("no `{name}`")))
        };
        let at: BTreeMap<String, BTreeMap<String, BTreeMap<String, usize>>> =
            serde_json::from_value(part("at")?).map_err(|e| bad(&e.to_string()))?;
        if at
            .values()
            .flat_map(|t| t.values())
            .flat_map(|f| f.values())
            .any(|i| *i >= pairs.len())
        {
            return Err(bad("a field points at a text that is not there"));
        }
        Ok(LocaleTexts {
            locale: locale.to_string(),
            pairs,
            at,
            unseen: serde_json::from_value(part("unseen")?).map_err(|e| bad(&e.to_string()))?,
        })
    }
}

/// One part of a message of the catalog: a text, or a value by name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Value(String),
}

type Message = Vec<Part>;

/// The translated messages of a release (`contract/<release>/locales/messages.json`, from the reference's own catalogs).
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    locales: Vec<String>,
    /// English name of a view -> locale -> message.
    names: BTreeMap<String, BTreeMap<String, Message>>,
    /// English name of a navigation menu item -> locale -> message.
    menu_names: BTreeMap<String, BTreeMap<String, Message>>,
    /// What a refusal can say: (English, locale -> message), the texts without a value first.
    plain: BTreeMap<String, BTreeMap<String, Message>>,
    templates: Vec<(Message, BTreeMap<String, Message>)>,
}

/// One entry of the table: the English text, the same in parts, and by locale.
type Entry = (String, Message, BTreeMap<String, Message>);

/// The placeholders of a name that the reference fills from the view's object.
const OBJECT_LABELS: [(&str, &str); 2] = [
    ("{objectLabelSingular}", "labelSingular"),
    ("{objectLabelPlural}", "labelPlural"),
];

impl Catalog {
    pub fn parse(text: &str) -> Result<Catalog, StateError> {
        let bad = |what: String| StateError::Config(format!("the locale messages: {what}"));
        let v: Value = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
        let message = |v: &Value| -> Result<Message, StateError> {
            v.as_array()
                .ok_or_else(|| bad("a message is not a list of parts".into()))?
                .iter()
                .map(|p| match p {
                    Value::String(s) => Ok(Part::Text(s.clone())),
                    Value::Array(a) => match a.as_slice() {
                        [Value::String(name)] => Ok(Part::Value(name.clone())),
                        _ => Err(bad(format!("the part {p} is not [name]"))),
                    },
                    _ => Err(bad(format!("the part {p}"))),
                })
                .collect()
        };
        let table = |name: &str| -> Result<Vec<Entry>, StateError> {
            v.get(name)
                .and_then(Value::as_object)
                .ok_or_else(|| bad(format!("no object `{name}`")))?
                .iter()
                .map(|(text, m)| {
                    let translated = m
                        .get("translated")
                        .and_then(Value::as_object)
                        .ok_or_else(|| bad(format!("{text:?} has no `translated`")))?
                        .iter()
                        .map(|(l, m)| Ok((l.clone(), message(m)?)))
                        .collect::<Result<_, StateError>>()?;
                    Ok((text.clone(), message(&m["english"])?, translated))
                })
                .collect()
        };
        let by_name = |name: &str| -> Result<BTreeMap<_, _>, StateError> {
            Ok(table(name)?.into_iter().map(|(t, _, m)| (t, m)).collect())
        };
        let mut out = Catalog {
            locales: v
                .get("locales")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("no list `locales`".into()))?
                .iter()
                .filter_map(|l| l.as_str().map(str::to_string))
                .collect(),
            names: by_name("names")?,
            menu_names: by_name("menu_names")?,
            ..Catalog::default()
        };
        for (text, english, translated) in table("messages")? {
            if english.iter().all(|p| matches!(p, Part::Text(_))) {
                out.plain.insert(text, translated);
            } else {
                out.templates.push((english, translated));
            }
        }
        // where two templates fit a text, the one that says more of it by itself is the message
        let said = |m: &Message| -> usize {
            m.iter()
                .map(|p| match p {
                    Part::Text(t) => t.len(),
                    Part::Value(_) => 0,
                })
                .sum()
        };
        out.templates
            .sort_by_key(|(m, _)| std::cmp::Reverse(said(m)));
        Ok(out)
    }

    /// The locales of the reference, in its order.
    pub fn locales(&self) -> &[String] {
        &self.locales
    }

    /// The name a client gave a view, as the reference shows it in `locale`: a name of the catalog is translated, any other stays.
    /// The placeholders of the object's labels are left as written.
    pub fn view_name(&self, locale: &str, name: &str) -> String {
        named(&self.names, locale, name)
    }

    /// The name of a navigation menu item, in the same way.
    pub fn menu_name(&self, locale: &str, name: &str) -> String {
        named(&self.menu_names, locale, name)
    }

    /// The text of a refusal in `locale`; `None` when it is no message of the table.
    pub fn refusal(&self, locale: &str, text: &str) -> Option<String> {
        if let Some(translated) = self.plain.get(text) {
            return Some(match translated.get(locale) {
                Some(message) => filled(message, &BTreeMap::new()),
                None => text.to_string(),
            });
        }
        self.templates.iter().find_map(|(english, translated)| {
            let values = values_of(english, text)?;
            Some(match translated.get(locale) {
                Some(message) => filled(message, &values),
                None => text.to_string(),
            })
        })
    }
}

fn named(names: &BTreeMap<String, BTreeMap<String, Message>>, locale: &str, name: &str) -> String {
    match names.get(name).and_then(|m| m.get(locale)) {
        Some(message) => filled(message, &BTreeMap::new()),
        None => name.to_string(),
    }
}

fn filled(message: &Message, values: &BTreeMap<String, String>) -> String {
    message
        .iter()
        .map(|p| match p {
            Part::Text(t) => t.clone(),
            Part::Value(name) => values
                .get(name)
                .cloned()
                .unwrap_or_else(|| format!("{{{name}}}")),
        })
        .collect()
}

/// The values with which `english` says `text`: each text part where it is first met after the one before, the last at the end.
fn values_of(english: &Message, text: &str) -> Option<BTreeMap<String, String>> {
    let mut values = BTreeMap::new();
    let mut rest = text;
    let mut open: Option<&str> = None;
    for (i, part) in english.iter().enumerate() {
        match part {
            Part::Value(name) => {
                if open.is_some() {
                    return None;
                }
                open = Some(name);
            }
            Part::Text(t) => {
                let last = i + 1 == english.len();
                let at = match open {
                    None => rest.starts_with(t.as_str()).then_some(0),
                    Some(_) if last => rest
                        .len()
                        .checked_sub(t.len())
                        .filter(|_| rest.ends_with(t.as_str())),
                    Some(_) => rest.find(t.as_str()),
                }?;
                if let Some(name) = open.take() {
                    values.insert(name.to_string(), rest[..at].to_string());
                }
                rest = &rest[at + t.len()..];
            }
        }
    }
    match open {
        Some(name) => {
            values.insert(name.to_string(), rest.to_string());
        }
        None if !rest.is_empty() => return None,
        None => {}
    }
    Some(values)
}

/// The language a request is answered in: the locale's texts and the catalog. `texts` is `None` for English.
#[derive(Clone, Copy)]
pub struct Language<'a> {
    pub catalog: &'a Catalog,
    pub texts: Option<&'a LocaleTexts>,
}

impl<'a> Language<'a> {
    pub fn locale(&self) -> &'a str {
        self.texts.map_or("en", |t| t.locale.as_str())
    }

    /// What a field of an entity shows, when that is not the stored value: `None` for a field the reference does not translate and for one
    /// that reads the same.
    pub fn shown(
        &self,
        config: &Config,
        state: &State,
        type_name: &str,
        id: &str,
        field: &str,
        stored: &Value,
    ) -> Result<Option<Value>, Refusal> {
        let Value::String(stored) = stored else {
            return Ok(None);
        };
        if !config.is_translated(type_name, field) {
            return Ok(None);
        }
        let shown = if matches!(type_name, "View" | "MinimalView") && state.views.named.contains(id)
        {
            self.view_name(state, id, stored)?
        } else if type_name == navigation::TYPE {
            self.menu_name(id, stored)?
        } else {
            match self.texts {
                Some(texts) => texts.text(type_name, id, field, stored)?.to_string(),
                None => return Ok(None),
            }
        };
        Ok((shown != *stored).then_some(Value::String(shown)))
    }

    /// The name of a navigation menu item: by the catalog whoever gave it, since the reference lets nothing override it. An imported name
    /// that the import showed otherwise is refused.
    pub fn menu_name(&self, id: &str, name: &str) -> Result<String, Refusal> {
        let shown = self.catalog.menu_name(self.locale(), name);
        let imported = self
            .texts
            .and_then(|t| t.pair(navigation::TYPE, id, "name"))
            .filter(|(from, _)| from == name);
        match imported {
            Some((_, to)) if *to != shown => Err(Refusal::new(
                "locale",
                format!(
                    "the name of the navigation menu item {id} is {to:?} in the locale {} and not by the catalog",
                    self.locale()
                ),
            )),
            _ => Ok(shown),
        }
    }

    /// The name of a view that was named by a write here (`name`, what the client gave), its object's labels filled in.
    pub fn view_name(&self, state: &State, id: &str, name: &str) -> Result<String, Refusal> {
        let Some(Row::View(view)) = state.views.get(Kind::View, id).map(|h| &h.row) else {
            return Ok(name.to_string());
        };
        if state.name_is_override(id) {
            // the reference shows a name that is an override as it was written, in every locale
            if OBJECT_LABELS.iter().any(|(p, _)| name.contains(p)) {
                return Err(Refusal::new(
                    "not-observed",
                    format!("the view {id} is named {name:?} by an override: what the reference shows for a placeholder there was not observed"),
                ));
            }
            return Ok(name.to_string());
        }
        let mut shown = self.catalog.view_name(self.locale(), name);
        for (placeholder, field) in OBJECT_LABELS {
            if !name.contains(placeholder) {
                continue;
            }
            let object = &view.object_metadata_id;
            let label = state
                .entity("Object", object)
                .and_then(|o| o.get(field))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    Refusal::new("not-imported", format!("Object.{field} of {object}"))
                })?;
            let label = match self.texts {
                Some(texts) => texts.text("Object", object, field, label)?,
                None => label,
            };
            shown = shown.replace(placeholder, &capitalised(label));
        }
        Ok(shown)
    }

    /// The name of a view as the frames of a write carry it: translated, the placeholders left as written. Seen for a name a client gave;
    /// an override, and an imported name that is not simply one of the catalog, are refused.
    pub fn frame_name(&self, state: &State, id: &str, name: &str) -> Result<String, Refusal> {
        let refused = |what: &str| {
            Err(Refusal::new(
                "locale",
                format!(
                    "{what} (view {id}) in a frame was not observed in {}",
                    self.locale()
                ),
            ))
        };
        if state.name_is_override(id) {
            return refused("a name that is an override");
        }
        let shown = self.catalog.view_name(self.locale(), name);
        if let (Some(texts), false) = (self.texts, state.views.named.contains(id)) {
            if texts.text("View", id, "name", name)? != shown {
                return refused("an imported name that is not one of the catalog");
            }
        }
        Ok(shown)
    }
}

fn capitalised(label: &str) -> String {
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The locales the reference knows, in its order (`APP_LOCALES`), and how a header or a stored locale is read.
pub fn normalised<'a>(locales: &'a [String], asked: Option<&str>) -> &'a str {
    let source = locales.first().map_or("en", String::as_str);
    let Some(asked) = asked else {
        return source;
    };
    if let Some(l) = locales.iter().find(|l| *l == asked) {
        return l;
    }
    if let Some(l) = locales.iter().find(|l| l.eq_ignore_ascii_case(asked)) {
        return l;
    }
    let language = asked.split('-').next().unwrap_or("").to_lowercase();
    locales
        .iter()
        .find(|l| {
            l.split('-')
                .next()
                .is_some_and(|x| x.to_lowercase() == language)
        })
        .map_or(source, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(rows: &[(&str, &str, &str, Option<&str>)]) -> SeenTexts {
        let mut out = SeenTexts::new();
        for (type_name, id, field, text) in rows {
            out.entry((type_name.to_string(), id.to_string()))
                .or_default()
                .insert(field.to_string(), text.map(str::to_string));
        }
        out
    }

    #[test]
    fn the_texts_of_a_locale_are_what_differs_from_english() {
        let english = seen(&[
            ("View", "v1", "name", Some("All Campaigns")),
            ("View", "v2", "name", Some("All Campaigns")),
            ("View", "v3", "name", Some("Mine")),
            ("Object", "o1", "labelSingular", Some("Company")),
            ("Object", "o1", "description", None),
            ("Object", "o2", "labelSingular", Some("Person")),
        ]);
        let german = seen(&[
            ("View", "v1", "name", Some("Alle Kampagnen")),
            ("View", "v2", "name", Some("Alle Campaigns")),
            ("View", "v3", "name", Some("Mine")),
            ("Object", "o1", "labelSingular", Some("Unternehmen")),
            ("Object", "o1", "description", None),
        ]);
        let made = LocaleTexts::from_passes("de-DE", &english, &german);
        assert_eq!(made.counts(), (3, 1));
        let texts = LocaleTexts::from_text("de-DE", &made.to_text()).unwrap();
        assert_eq!(texts, made);
        let text = |t, id, field, english| texts.text(t, id, field, english).map(str::to_string);
        // one English text, two translations: by the entity
        assert_eq!(
            text("View", "v1", "name", "All Campaigns").unwrap(),
            "Alle Kampagnen"
        );
        assert_eq!(
            text("View", "v2", "name", "All Campaigns").unwrap(),
            "Alle Campaigns"
        );
        assert_eq!(text("View", "v3", "name", "Mine").unwrap(), "Mine");
        let changed = text("View", "v1", "name", "Renamed").unwrap_err();
        assert!(changed.message.contains("changed"), "{changed}");
        let unseen = text("Object", "o2", "labelSingular", "Person").unwrap_err();
        assert!(unseen.message.contains("not imported"), "{unseen}");
    }

    #[test]
    fn a_stored_locale_of_another_format_is_not_read() {
        let error =
            LocaleTexts::from_text("de-DE", r#"{"format":2,"texts":[],"at":{},"unseen":{}}"#)
                .unwrap_err();
        assert!(error.to_string().contains("format"), "{error}");
        assert!(LocaleTexts::from_text(
            "de-DE",
            r#"{"format":1,"texts":[],"at":{"View":{"v":{"name":0}}},"unseen":{}}"#
        )
        .is_err());
    }

    fn catalog() -> Catalog {
        Catalog::parse(
            &json!({
                "locales": ["en", "de-DE"],
                "names": {
                    "Open": { "english": ["Open"], "translated": { "de-DE": ["Öffnen"] } },
                    "All {objectLabelPlural}": {
                        "english": ["All ", ["objectLabelPlural"]],
                        "translated": { "de-DE": ["Alle ", ["objectLabelPlural"]] } }
                },
                "menu_names": {
                    "Home": { "english": ["Home"], "translated": { "de-DE": ["Startseite"] } }
                },
                "messages": {
                    "Wrong": { "english": ["Wrong"], "translated": { "de-DE": ["Falsch"] } },
                    "Invalid value: \"{v}\"": {
                        "english": ["Invalid value: \"", ["v"], "\""],
                        "translated": { "de-DE": ["Ungültig: \"", ["v"], "\""] } },
                    "Operand {a} on {b}.": {
                        "english": ["Operand ", ["a"], " on ", ["b"], "."],
                        "translated": { "de-DE": [["b"], " kennt ", ["a"], " nicht."] } }
                }
            })
            .to_string(),
        )
        .unwrap()
    }

    #[test]
    fn a_message_is_told_by_its_text_and_keeps_its_values() {
        let c = catalog();
        let shown = |text| c.refusal("de-DE", text);
        assert_eq!(shown("Wrong").unwrap(), "Falsch");
        assert_eq!(
            shown("Invalid value: \"a \"b\" c\"").unwrap(),
            "Ungültig: \"a \"b\" c\""
        );
        assert_eq!(
            shown("Operand IS on TEXT.").unwrap(),
            "TEXT kennt IS nicht."
        );
        assert_eq!(shown("Something else"), None);
        assert_eq!(c.refusal("en", "Wrong").unwrap(), "Wrong");
    }

    #[test]
    fn a_name_of_the_catalog_is_translated_with_its_letters_as_they_are() {
        let c = catalog();
        assert_eq!(c.view_name("de-DE", "Open"), "Öffnen");
        assert_eq!(c.view_name("de-DE", "open"), "open");
        assert_eq!(
            c.view_name("de-DE", "All {objectLabelPlural}"),
            "Alle {objectLabelPlural}"
        );
    }

    #[test]
    fn a_menu_item_is_named_by_the_catalog_whoever_named_it() {
        let c = catalog();
        let item = |id, name| (navigation::TYPE, id, "name", Some(name));
        let english = seen(&[item("shipped", "Home"), item("odd", "Chats")]);
        let german = seen(&[item("shipped", "Startseite"), item("odd", "Plausch")]);
        let texts = LocaleTexts::from_passes("de-DE", &english, &german);
        let language = Language {
            catalog: &c,
            texts: Some(&texts),
        };
        let named = |id, name| language.menu_name(id, name);
        assert_eq!(named("shipped", "Home").unwrap(), "Startseite");
        assert_eq!(named("shipped", "Renamed").unwrap(), "Renamed");
        assert_eq!(named("made here", "Home").unwrap(), "Startseite");
        assert_eq!(named("made here", "Open").unwrap(), "Open");
        let refused = named("odd", "Chats").unwrap_err();
        assert!(refused.message.contains("not by the catalog"), "{refused}");
        let english = Language {
            catalog: &c,
            texts: None,
        };
        assert_eq!(english.menu_name("shipped", "Home").unwrap(), "Home");
    }
}
