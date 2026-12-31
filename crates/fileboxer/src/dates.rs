//! The dates of the format are ticks of 100 ns since the year 1.

use std::sync::Arc;

use jiff::Timestamp;

const TICKS_PER_SECOND: i128 = 10_000_000;
const NANOSECONDS_PER_TICK: i128 = 100;
const EPOCH_TICKS: i128 = 62_135_596_800 * TICKS_PER_SECOND;

/// The last tick of the year 9999.
const MAXIMUM_TICKS: i64 = 3_155_378_975_999_999_999;

/// Gives the current date to a disk. Tests can use their own.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

pub(crate) fn to_ticks(date: Timestamp) -> i64 {
    let ticks = date.as_nanosecond().div_euclid(NANOSECONDS_PER_TICK) + EPOCH_TICKS;
    i64::try_from(ticks).unwrap_or_default().clamp(0, MAXIMUM_TICKS)
}

/// Returns nothing if the ticks are not a date.
pub(crate) fn from_ticks(ticks: i64) -> Option<Timestamp> {
    if !(0..=MAXIMUM_TICKS).contains(&ticks) {
        return None;
    }
    let nanoseconds = (i128::from(ticks) - EPOCH_TICKS) * NANOSECONDS_PER_TICK;
    // The very last day of 9999 does not exist in every time zone, so it is not a valid timestamp.
    Some(Timestamp::from_nanosecond(nanoseconds).unwrap_or(Timestamp::MAX))
}

/// Removes the precision that the format cannot store, so dates are the same before and after saving them.
pub(crate) fn round(date: Timestamp) -> Timestamp {
    from_ticks(to_ticks(date)).unwrap_or(date)
}
