//! Sizes, numbers and dates as each language writes them.

use fileboxer::{format_size_with, jiff::Timestamp, jiff::tz::TimeZone, parse_size};

use crate::texts::{Language, language, tr, tr_with};

/// A size with the best unit, such as `1.5 MB`.
pub fn size(bytes: u64) -> String {
    let units: Vec<&str> = tr("SizeUnits").split(',').collect();
    let separator = if language() == Language::English { "." } else { "," };
    format_size_with(bytes, separator, units.as_slice().try_into().expect("there are seven units"))
}

/// A size with the best unit and also in bytes.
pub fn exact_size(bytes: u64) -> String {
    tr_with("ExactSize", &[&size(bytes), &number(bytes)])
}

/// A number with its digits in groups.
pub fn number(value: u64) -> String {
    let separator = match language() {
        Language::English => ',',
        Language::Portuguese => '\u{a0}',
        Language::French => '\u{202f}',
        Language::Spanish => '.',
    };
    let digits = value.to_string();
    let mut result = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(separator);
        }
        result.push(digit);
    }
    result
}

/// A fraction as a percentage.
pub fn percentage(fraction: f64) -> String {
    let space = match language() {
        Language::English | Language::Portuguese => "",
        Language::French => "\u{202f}",
        Language::Spanish => "\u{a0}",
    };
    format!("{:.0}{space}%", fraction * 100.0)
}

/// Reads a size written in any of the languages.
pub fn read_size(text: &str) -> Option<u64> {
    parse_size(&text.replace(',', ".").replace(['o', 'O'], "B"))
}

/// A date and time, in the time zone of the computer.
pub fn date(date: Timestamp) -> String {
    let format = if language() == Language::Spanish { "%-d/%-m/%Y %-H:%M" } else { "%d/%m/%Y %H:%M" };
    date.to_zoned_datetime(TimeZone::system()).strftime(format).to_string()
}

/// `Yes` or `No`.
pub fn yes_or_no(value: bool) -> &'static str {
    if value { tr("Yes") } else { tr("No") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts::set_language;

    #[test]
    fn numbers_follow_the_language() {
        assert_eq!(exact_size(1_234_567), "1.18 MB (1,234,567 bytes)");
        assert_eq!(percentage(0.426), "43%");
        set_language(Some(Language::French));
        assert_eq!(exact_size(1_234_567), "1,18 Mo (1\u{202f}234\u{202f}567 octets)");
        assert_eq!(percentage(1.0), "100\u{202f}%");
    }

    #[test]
    fn sizes_are_read_in_any_language() {
        assert_eq!(read_size("1.5 KB"), Some(1536));
        assert_eq!(read_size("1,5 Ko"), Some(1536));
        assert_eq!(read_size("700"), Some(700));
        assert_eq!(read_size("many"), None);
    }
}
