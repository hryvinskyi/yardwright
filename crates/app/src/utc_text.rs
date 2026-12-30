//! Moments as a sentence for a person names them, in UTC.

use time::{OffsetDateTime, UtcOffset};

/// A moment to the minute as a person reads it: `2026-03-09 14:40 UTC`.
pub fn utc_minute(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{} {:02}:{:02} UTC", at.date(), at.hour(), at.minute())
}

/// A time to the second as a sentence names it: `14:05:09 UTC`.
pub(crate) fn utc_time(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{:02}:{:02}:{:02} UTC", at.hour(), at.minute(), at.second())
}

/// A time as a sentence names it: `14:05 UTC`.
pub(crate) fn utc_clock(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{:02}:{:02} UTC", at.hour(), at.minute())
}
