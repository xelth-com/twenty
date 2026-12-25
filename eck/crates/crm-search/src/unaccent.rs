//! The reference's `public.unaccent_immutable`: `contrib/unaccent` of PostgreSQL 16 with its stock rules file, which is kept
//! as it is (`data/unaccent.rules`, licence `data/POSTGRESQL-LICENSE`; the md5 of the reference's own file is the same).

use std::collections::HashMap;
use std::sync::OnceLock;

const RULES: &str = include_str!("../data/unaccent.rules");

/// Every source of the stock file is one character, so the longest match of the original is a lookup.
fn rules() -> &'static HashMap<char, &'static str> {
    static MAP: OnceLock<HashMap<char, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        RULES
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let source = parts.next()?;
                Some((source.chars().next()?, parts.next().unwrap_or("")))
            })
            .collect()
    })
}

pub fn unaccent(text: &str) -> String {
    let rules = rules();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match rules.get(&c) {
            Some(to) if !c.is_ascii() => out.push_str(to),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_has_a_source_of_one_character() {
        let lines: Vec<&str> = RULES.lines().collect();
        assert_eq!(lines.len(), 1650);
        for line in lines {
            let source = line.split_whitespace().next().unwrap_or("");
            assert_eq!(source.chars().count(), 1, "{line}");
            assert!(!source.is_ascii(), "{line}");
        }
        assert_eq!(rules().len(), 1650);
    }
}
