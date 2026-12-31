//! Comparisons of names that ignore the case, with the same rules on every system and implementation.

use std::cmp::Ordering;

/// The upper case of a character, if it is a single one that does not depend on the language.
pub(crate) fn to_upper(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_uppercase();
    }
    // The dotless i and the long s would become plain letters.
    if matches!(c, '\u{131}' | '\u{17f}') {
        return c;
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

pub(crate) fn to_upper_text(text: &str) -> String {
    text.chars().map(to_upper).collect()
}

/// Orders names without looking at the case, and then by case, so the order is always the same.
pub(crate) fn compare_names(left: &str, right: &str) -> Ordering {
    left.chars().map(to_upper).cmp(right.chars().map(to_upper)).then_with(|| left.cmp(right))
}
