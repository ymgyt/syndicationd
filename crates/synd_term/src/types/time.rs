use jiff::{Timestamp, tz::TimeZone};
use jiff_humanize::Humanizer;

pub trait TimeExt {
    fn local_ymd(&self) -> String;
    fn local_ymd_hm(&self) -> String;
    fn relative(&self, now: Timestamp) -> String;
    fn relative_short(&self, now: Timestamp) -> String;
}

impl TimeExt for Timestamp {
    fn local_ymd(&self) -> String {
        format_local(self, "%Y-%m-%d")
    }

    fn local_ymd_hm(&self) -> String {
        format_local(self, "%Y-%m-%d %H:%M (%:z)")
    }

    fn relative(&self, now: Timestamp) -> String {
        format_relative(*self, now, &Humanizer::new())
    }

    fn relative_short(&self, now: Timestamp) -> String {
        format_relative(*self, now, &Humanizer::new().narrow())
    }
}

pub(crate) fn format_local(time: &Timestamp, format: &str) -> String {
    #[cfg(not(feature = "integration"))]
    let zone = TimeZone::system();
    #[cfg(feature = "integration")]
    let zone = TimeZone::UTC;
    time.to_zoned_datetime(zone).strftime(format).to_string()
}

fn format_relative(time: Timestamp, now: Timestamp, humanizer: &Humanizer<'_>) -> String {
    humanizer
        .timestamps(time, now)
        .unwrap_or_else(|_| humanizer.signed_duration(time - now))
        .to_string()
}
