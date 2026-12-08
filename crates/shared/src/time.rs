use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A UTC timestamp used for created/updated fields on notes.
///
/// Wraps [`chrono::DateTime<Utc>`] so the serialized form stays a single,
/// stable RFC 3339 string in frontmatter and index rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(DateTime<Utc>);

impl Timestamp {
    pub fn now() -> Self {
        Self(truncate_to_seconds(Utc::now()))
    }

    pub fn from_datetime(dt: DateTime<Utc>) -> Self {
        Self(truncate_to_seconds(dt))
    }

    pub fn as_datetime(&self) -> DateTime<Utc> {
        self.0
    }

    /// Unix seconds, the form stored in SQLite for cheap ordering.
    pub fn unix(&self) -> i64 {
        self.0.timestamp()
    }

    pub fn from_unix(secs: i64) -> Option<Self> {
        DateTime::from_timestamp(secs, 0).map(Self)
    }

    /// Second precision, the form stored in frontmatter.
    ///
    /// Whole seconds keep `created`/`updated` readable and make the file diff
    /// stable — two writes within the same second cannot perturb it.
    pub fn truncated(&self) -> Self {
        Self(truncate_to_seconds(self.0))
    }

    /// Compact relative label for the note list, matching the reference UI:
    /// `12 seconds ago`, `2 hours ago`, `4 days ago`, `1 week ago`.
    pub fn humanize(&self) -> String {
        let now = Utc::now();
        let secs = (now - self.0).num_seconds().max(0);

        let (value, unit) = match secs {
            0..=1 => return "just now".to_string(),
            2..=59 => (secs, "second"),
            60..=3599 => (secs / 60, "minute"),
            3600..=86_399 => (secs / 3600, "hour"),
            86_400..=604_799 => (secs / 86_400, "day"),
            604_800..=2_419_199 => (secs / 604_800, "week"),
            2_419_200..=31_535_999 => (secs / 2_419_200, "month"),
            _ => (secs / 31_536_000, "year"),
        };

        let plural = if value == 1 { "" } else { "s" };
        format!("{value} {unit}{plural} ago")
    }
}

fn truncate_to_seconds(dt: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp(dt.timestamp(), 0).unwrap_or(dt)
}

impl Default for Timestamp {
    fn default() -> Self {
        Self::now()
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.to_rfc3339())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_round_trip_is_second_precision() {
        let ts = Timestamp::now();
        let restored = Timestamp::from_unix(ts.unix()).unwrap();
        // `unix()` is whole seconds, so compare at that granularity.
        assert_eq!(ts.unix(), restored.unix());
    }

    #[test]
    fn timestamps_are_second_precision() {
        let ts = Timestamp::now();
        assert_eq!(ts.as_datetime().timestamp_subsec_nanos(), 0);
        // Frontmatter stays readable: no nanoseconds in the serialized form.
        let rendered = ts.to_string();
        assert!(
            !rendered.contains('.'),
            "unexpected fractional seconds: {rendered}"
        );
    }

    #[test]
    fn humanize_buckets() {
        let now = Utc::now();
        let ago = |secs: i64| Timestamp::from_datetime(now - chrono::Duration::seconds(secs));

        assert_eq!(ago(0).humanize(), "just now");
        assert_eq!(ago(30).humanize(), "30 seconds ago");
        assert_eq!(ago(120).humanize(), "2 minutes ago");
        assert_eq!(ago(7200).humanize(), "2 hours ago");
        assert_eq!(ago(4 * 86_400).humanize(), "4 days ago");
        assert_eq!(ago(7 * 86_400).humanize(), "1 week ago");
    }
}
