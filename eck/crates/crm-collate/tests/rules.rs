//! Small facts, each one an answer of the reference (`tools/pg-collate.sh order`), written
//! down as a sequence that Postgres returned. The golden sets prove the whole; these say
//! what each rule of `docs/notes/text-collation.md` looks like.

use crm_collate::{compare, sort_key, NotCovered, COLLATION};
use std::cmp::Ordering;

/// `s` is in strictly ascending order under the keys, and under `compare`.
fn ascending(s: &[&str]) {
    for w in s.windows(2) {
        let (a, b) = (sort_key(w[0]).unwrap(), sort_key(w[1]).unwrap());
        assert!(a < b, "{:?} should sort before {:?}", w[0], w[1]);
        assert_eq!(compare(w[0], w[1]).unwrap(), Ordering::Less);
        assert_eq!(compare(w[1], w[0]).unwrap(), Ordering::Greater);
    }
}

#[test]
fn the_collation_is_named() {
    assert_eq!(COLLATION, "glibc-2.41/en_US.utf8");
}

#[test]
fn the_twenty_strings_of_the_specification() {
    // asked of Postgres on 2026-11-19, as given in WP-048
    ascending(&[
        "", "10", "9", " a", "-a", "a", "A", "ä", "a b", "a-b", "ab", "apple", "b", "B", "resume",
        "Resume", "résumé", "Zebra", "я", "Я",
    ]);
}

#[test]
fn nul_is_not_covered() {
    let e: NotCovered = sort_key("ab\0c").unwrap_err();
    assert_eq!(e.at, '\0');
    assert!(compare("a", "\0").is_err());
}

#[test]
fn equal_collation_falls_back_to_the_bytes() {
    // a soft hyphen is ignorable at every level but the last, where it has a weight of its
    // own: the strings differ, and the shorter one is first
    ascending(&["a", "a\u{00AD}"]);
    assert_eq!(sort_key("abc").unwrap(), sort_key("abc").unwrap());
}

#[test]
fn level_1_and_3_case_after_letter() {
    ascending(&["a", "A", "b", "B"]);
    // the case difference of an earlier letter outranks any later one
    ascending(&["ab", "aB", "Ab", "AB"]);
}

#[test]
fn level_4_punctuation_and_spaces_do_not_count_before_the_last_level() {
    // asked: every string over { space, 'a', 'b' } up to length 4
    ascending(&[
        "", " ", "  ", "   ", "   a", "  a", "  a ", " a", " a ", "a", "a ", "a  ", "ab",
    ]);
    ascending(&["a b", "a-b", "a_b", "ab"]);
}

#[test]
fn unlisted_code_points_are_a_run_of_ignorable_bytes() {
    // asked: a{U+20000}b, a{U+3400}b, ... a{U+0378}b, a{U+0001}b, 'a b', 'ab': more UTF-8
    // bytes sort first, within the same length the bytes decide
    ascending(&[
        "a\u{20000}b",
        "a\u{3400}b",
        "a\u{AC00}b",
        "a\u{AC01}b",
        "a\u{E000}b",
        "a\u{E001}b",
        "a\u{378}b",
        "a\u{379}b",
        "a\u{1}b",
        "a b",
        "ab",
    ]);
    // an unlisted byte weighs what U+0001 weighs: they tie, then the bytes decide
    ascending(&[
        "\u{1}",
        "\u{1}\u{1}",
        "\u{378}",
        "\u{1}\u{1}\u{1}",
        "\u{1}\u{378}",
        "\u{378}\u{1}",
        "\u{3400}",
    ]);
    ascending(&["\u{378}\u{2}", "\u{1}\u{2}", "\u{2}"]);
}

#[test]
fn level_2_accents_are_read_backward_in_a_run_of_marks() {
    // asked: marks only, and a letter followed by two marks
    ascending(&["\u{300}\u{301}", "\u{301}\u{300}"]);
    ascending(&["e\u{300}\u{301}", "e\u{301}\u{300}"]);
    // but marks that are not adjacent keep their order
    ascending(&["e\u{301}a\u{300}", "e\u{300}a\u{301}"]);
    // and a string of letters and one mark is plainly forward
    ascending(&["ba\u{301}", "b\u{301}a", "\u{301}ba"]);
}

#[test]
fn level_2_a_run_that_a_letter_ends_loses_an_element() {
    // asked: '0 A' is smaller than '0a' although a capital sorts after a small letter,
    // because the digit's level-2 weight is lost; with two spaces it is not
    ascending(&["0 a", "0 A", "0a"]);
    ascending(&["0 \u{FF21}", "0a"]);
    ascending(&["0  a", "0a"]);
    assert_eq!(compare("0a", "0  A").unwrap(), Ordering::Less);
    // the letter before a run does not matter, nor do spaces before it
    ascending(&["b0 \u{FF21}", "b0a"]);
    ascending(&[" 0 \u{FF21}", " 0a"]);
}

#[test]
fn level_4_counts_the_ideographs_before_a_weight() {
    // asked: '000 U+4E2D' before '000 U+4E2D U+0378': the unlisted bytes of the second
    // come after one ignored element, the space of the first after none
    ascending(&["000 \u{4E2D}", "000\u{4E2D}\u{378}"]);
    // every ideograph in front of a run lets one more element of it be lost
    ascending(&["\u{4E2D}0 \u{FF21}", "\u{4E2D}0a"]);
    ascending(&["\u{4E2D}0  \u{FF21}", "\u{4E2D}0a"]);
    assert_eq!(
        compare("\u{4E2D}0   \u{FF21}", "\u{4E2D}0a").unwrap(),
        Ordering::Greater
    );
}
