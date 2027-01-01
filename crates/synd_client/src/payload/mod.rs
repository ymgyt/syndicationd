pub(crate) mod event;
mod page;
mod subscription;
mod timeline;

pub use event::TimelineChangeEvent;
pub use page::{Connection, PageInfo};
pub use subscription::{
    CrawlPolicy, CrawlPolicyInput, EntryMeta, EntryMetaConnection, FeedDetails, GraphqlFeedType,
    InvalidPollingInterval, PollingIntervalSeconds, PollingPolicy, PollingPolicyInput,
    ResponseCode, ResponseStatus, SubscribeFeedInput, SubscribeFeedPayload, SubscribeOutcome,
    Subscription, SubscriptionConnection, SubscriptionsRequest, UnsubscribeDisposition,
    UnsubscribeFeedPayload, UnsupportedFeedType,
};
pub use synd_domain::{
    event::{SubscriptionState, SubscriptionStateChanged},
    feed::{
        Link, LinkTarget,
        entry::{Category as EntryCategory, EntryId},
    },
    subscription::{SubscriptionId, SubscriptionRequestId},
    timeline::TimelineName,
};
pub use synd_registry::query::{Sort, SortDirection, SubscriptionSortKey};
pub use timeline::{
    CreateTimelineInput, CreateTimelinePayload, Entry, EntryExcerpt, Feed, FeedMeta,
    SubscriptionMeta, Timeline, TimelineChange, TimelineChangesPayload, TimelineEntriesRequest,
    TimelineEntryConnection, TimelineId,
};
