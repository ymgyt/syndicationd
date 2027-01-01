use client::{Excerpt, payload::EntryPayload};

use crate::{
    matcher::Matcher,
    types::gh::Notification,
    ui::widgets::filter::{FilterResult, Filterable},
    ui::widgets::subscription::Subscription,
};

#[derive(Default, Clone, Debug)]
pub(crate) struct MatcherFilterer {
    matcher: Matcher,
}

impl MatcherFilterer {
    pub(crate) fn new(matcher: Matcher) -> Self {
        Self { matcher }
    }
}

impl Filterable<EntryPayload<Excerpt>> for MatcherFilterer {
    fn filter(&self, payload: &EntryPayload<Excerpt>) -> super::FilterResult {
        if self
            .matcher
            .r#match(payload.entry.title().map_or("", |title| title.as_str()))
            || self
                .matcher
                .r#match(payload.feed.title().map_or("", |title| title.as_str()))
        {
            FilterResult::Use
        } else {
            FilterResult::Discard
        }
    }
}

impl Filterable<Subscription> for MatcherFilterer {
    fn filter(&self, feed: &Subscription) -> super::FilterResult {
        let matches = match feed {
            Subscription::Requested(request) => self.matcher.r#match(request.url.as_str()),
            Subscription::Subscribed(feed) => {
                self.matcher
                    .r#match(feed.title.as_deref().unwrap_or_default())
                    || self
                        .matcher
                        .r#match(feed.website_url.as_deref().unwrap_or_default())
            }
        };
        if matches {
            FilterResult::Use
        } else {
            FilterResult::Discard
        }
    }
}

impl Filterable<Notification> for MatcherFilterer {
    fn filter(&self, n: &Notification) -> super::FilterResult {
        if self.matcher.r#match(n.title())
            || self.matcher.r#match(&n.repository.owner)
            || self.matcher.r#match(&n.repository.name)
        {
            FilterResult::Use
        } else {
            FilterResult::Discard
        }
    }
}
