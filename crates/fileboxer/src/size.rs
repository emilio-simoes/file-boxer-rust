//! Sizes in bytes, as people read and write them.

const FACTOR: u64 = 1024;
const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];

/// Writes a size with the most suitable unit and up to two decimal places, such as `1.5 MB`.
///
/// ```
/// assert_eq!(fileboxer::format_size(1536), "1.5 KB");
/// ```
#[must_use]
pub fn format_size(bytes: u64) -> String {
    format_size_with(bytes, ".", &UNITS)
}

/// Writes a size like [`format_size`], with the decimal separator and the units of another language.
///
/// ```
/// let units = ["o", "Ko", "Mo", "Go", "To", "Po", "Eo"];
/// assert_eq!(fileboxer::format_size_with(1536, ",", &units), "1,5 Ko");
/// ```
#[must_use]
pub fn format_size_with(bytes: u64, decimal_separator: &str, units: &[&str; 7]) -> String {
    let mut unit = 0;
    let mut divisor = 1u128;
    // 1023.999 KB would be rounded to 1024 KB, so it is already 1 MB.
    while u128::from(bytes) * 1000 >= divisor * 1_023_995 && unit < units.len() - 1 {
        divisor *= u128::from(FACTOR);
        unit += 1;
    }

    let hundredths = (u128::from(bytes) * 200 + divisor) / (divisor * 2);
    let decimals = format!("{:02}", hundredths % 100);
    let decimals = decimals.trim_end_matches('0');
    let separator = if decimals.is_empty() { "" } else { decimal_separator };
    format!("{}{separator}{decimals} {}", hundredths / 100, units[unit])
}

/// Reads a size such as `500`, `1.5GB`, `64 KiB` or `20m`. A kilobyte is always 1024 bytes.
///
/// ```
/// assert_eq!(fileboxer::parse_size("1.5 KB"), Some(1536));
/// assert_eq!(fileboxer::parse_size("many"), None);
/// ```
#[must_use]
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let (number, symbol) = text.split_at(end);
    let mut symbol = symbol.trim().to_uppercase();
    if symbol.chars().count() == 3 && symbol.chars().nth(1) == Some('I') {
        symbol.retain(|c| c != 'I');
    } else if symbol.chars().count() == 1 && symbol != "B" {
        symbol.push('B');
    }

    let unit = if symbol.is_empty() { 0 } else { UNITS.iter().position(|unit| *unit == symbol)? };
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if (whole.is_empty() && fraction.is_empty()) || fraction.contains('.') {
        return None;
    }

    let factor = u128::from(FACTOR).pow(u32::try_from(unit).ok()?);
    let whole = if whole.is_empty() { 0 } else { whole.parse::<u128>().ok()? };
    // More digits than these are smaller than a byte.
    let fraction = &fraction[..fraction.len().min(18)];
    let partial = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u128>().ok()? * factor / 10u128.pow(u32::try_from(fraction.len()).ok()?)
    };

    let bytes = whole.checked_mul(factor)?.checked_add(partial)?;
    // The format stores lengths as signed numbers.
    i64::try_from(bytes).ok().and_then(|bytes| u64::try_from(bytes).ok())
}
