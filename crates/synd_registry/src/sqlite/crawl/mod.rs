use chrono::{DateTime, TimeDelta, Utc};
use toasty::stmt::Timestamp;

pub(super) mod state;
pub(super) mod target;

fn utc_datetime(timestamp: Timestamp) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH
        + TimeDelta::seconds(timestamp.as_second())
        + TimeDelta::nanoseconds(i64::from(timestamp.subsec_nanosecond()))
}
