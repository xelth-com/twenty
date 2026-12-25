//! The order of the found records over all objects, and the cursor (`compare-search-records.ts`,
//! `decode-search-cursor-or-throw.ts`, `standard-objects-search-rank.constant.ts`).

use std::cmp::Ordering;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use crm_port::js::js_number_to_string;
use serde_json::Value;

/// How an object stands among the others: records of a higher group come first whatever their rank; the priority decides
/// between equal ranks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectRank {
    pub group: i8,
    pub priority: i8,
}

impl ObjectRank {
    /// The rank of a name no object of the workspace has.
    pub const OTHER: ObjectRank = ObjectRank {
        group: 0,
        priority: 0,
    };

    pub fn of(name_singular: &str, is_standard: bool) -> ObjectRank {
        let (group, priority) = match (is_standard, name_singular) {
            (false, _) => (1, 2),
            (true, "person") => (1, 5),
            (true, "company") => (1, 4),
            (true, "opportunity") => (1, 3),
            (true, "note") => (0, 2),
            (true, "task") => (0, 1),
            (true, _) => return ObjectRank::OTHER,
        };
        ObjectRank { group, priority }
    }
}

/// The two ranks of a record. Without search terms both are 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ranks {
    pub cover_density: f32,
    pub frequency: f32,
}

impl Ranks {
    /// The higher ranks first.
    pub fn compare(&self, other: &Ranks) -> Ordering {
        other
            .cover_density
            .total_cmp(&self.cover_density)
            .then(other.frequency.total_cmp(&self.frequency))
    }
}

/// A rank as the reference's client reads it: the shortest text of the 32-bit number, read as a double.
pub fn rank_number(rank: f32) -> f64 {
    rank.to_string().parse().unwrap_or(f64::from(rank))
}

/// Where a found record stands.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub object: ObjectRank,
    pub object_name: &'a str,
    pub ranks: Ranks,
    pub id: &'a str,
}

fn compare_js_strings(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The order of the answer.
pub fn compare_places(a: &Place, b: &Place) -> Ordering {
    b.object
        .group
        .cmp(&a.object.group)
        .then_with(|| a.ranks.compare(&b.ranks))
        .then(b.object.priority.cmp(&a.object.priority))
        .then_with(|| compare_js_strings(a.object_name, b.object_name))
        .then_with(|| compare_js_strings(a.id, b.id))
}

/// `encodeCursorData` of a record.
pub fn encode_cursor(ranks: Ranks, object_name: &str, id: &str) -> String {
    let number = |rank| js_number_to_string(rank_number(rank));
    URL_SAFE_NO_PAD.encode(format!(
        "{{\"lastRanks\":{{\"tsRankCD\":{},\"tsRank\":{}}},\"lastObjectNameSingular\":{},\"lastRecordId\":{}}}",
        number(ranks.cover_density),
        number(ranks.frequency),
        Value::from(object_name),
        Value::from(id),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorError {
    /// The reference answers `Invalid cursor: ...`.
    Invalid,
    /// What the reference does with it is not known here.
    NotKnown,
}

/// A decoded `after`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    /// `None` when a rank is outside the range of a 32-bit number: Postgres refuses to compare with it.
    pub ranks: Option<Ranks>,
    pub object_name: String,
    pub record_id: String,
}

/// `Buffer.from(text, 'base64')`: either alphabet, up to the first `=`, anything else skipped.
fn node_base64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut bits, mut held) = (0_u32, 0);
    for c in text.chars().take_while(|c| *c != '=') {
        let value = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => continue,
        };
        bits = (bits << 6) | value;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    out
}

impl Cursor {
    /// `decodeSearchCursorOrThrow`
    pub fn decode(after: &str) -> Result<Cursor, CursorError> {
        let bytes = node_base64(after);
        let text = String::from_utf8_lossy(&bytes);
        let value: Value = serde_json::from_str(&text).map_err(|_| {
            // the two parsers differ over a lone surrogate, a number out of range and the depth
            if text.contains("\\u") || text.contains(['e', 'E']) && text.contains("Ranks") {
                CursorError::NotKnown
            } else {
                CursorError::Invalid
            }
        })?;
        if value.is_null() {
            return Err(CursorError::NotKnown);
        }
        let number = |name: &str| value["lastRanks"][name].as_f64();
        let text = |name: &str| value[name].as_str().filter(|text| !text.is_empty());
        let (Some(cover_density), Some(frequency), Some(object_name), Some(record_id)) = (
            number("tsRankCD"),
            number("tsRank"),
            text("lastObjectNameSingular"),
            text("lastRecordId"),
        ) else {
            return Err(CursorError::Invalid);
        };
        // Postgres reads the number's text as `real`, and raises an error when that is out of its range
        let real = |number: f64| {
            let read: f32 = js_number_to_string(number).parse().ok()?;
            (read.is_finite() && (read != 0.0 || number == 0.0)).then_some(read)
        };
        let ranks = real(cover_density).zip(real(frequency));
        Ok(Cursor {
            ranks: ranks.map(|(cover_density, frequency)| Ranks {
                cover_density,
                frequency,
            }),
            object_name: object_name.to_owned(),
            record_id: record_id.to_owned(),
        })
    }

    /// Whether records of `object` that tie with the cursor in both ranks come after it; for the cursor's own object that is
    /// asked of the ids. Both objects are of one group.
    pub fn ties_follow(&self, object: ObjectRank, object_name: &str, own: ObjectRank) -> bool {
        object.priority < own.priority
            || object.priority == own.priority
                && compare_js_strings(object_name, &self.object_name).is_gt()
    }

    /// Whether a found record comes after the cursor, whose object has the rank `own`. The service leaves an object of a higher
    /// group out before it asks, and compares nothing with one of a lower group.
    pub fn is_before(&self, place: &Place, own: ObjectRank) -> bool {
        if place.object.group != own.group {
            return place.object.group < own.group;
        }
        match self.ranks.unwrap_or_default().compare(&place.ranks) {
            Ordering::Less => true,
            Ordering::Greater => false,
            Ordering::Equal if place.object_name == self.object_name => {
                place.id > self.record_id.as_str()
            }
            Ordering::Equal => self.ties_follow(place.object, place.object_name, own),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rank_is_the_shortest_number_of_its_32_bits() {
        assert_eq!(rank_number(0.1), 0.1);
        assert_eq!(rank_number(0.060_792_71), 0.06079271);
        assert_eq!(js_number_to_string(rank_number(1e-20)), "1e-20");
    }

    #[test]
    fn a_cursor_is_what_the_reference_writes() {
        let ranks = Ranks {
            cover_density: 0.1,
            frequency: 0.060_792_71,
        };
        let text = encode_cursor(ranks, "person", "0001");
        assert_eq!(
            String::from_utf8(node_base64(&text)).unwrap(),
            r#"{"lastRanks":{"tsRankCD":0.1,"tsRank":0.06079271},"lastObjectNameSingular":"person","lastRecordId":"0001"}"#
        );
        let read = Cursor::decode(&text).unwrap();
        assert_eq!(read.ranks, Some(ranks));
        assert_eq!((&*read.object_name, &*read.record_id), ("person", "0001"));
    }

    #[test]
    fn a_text_that_is_no_cursor_is_invalid() {
        assert_eq!(Cursor::decode("nonsense"), Err(CursorError::Invalid));
        assert_eq!(Cursor::decode("e30"), Err(CursorError::Invalid));
    }
}
