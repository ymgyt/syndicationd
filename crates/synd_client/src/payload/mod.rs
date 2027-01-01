pub(crate) mod event;
mod page;
mod subscription;
mod timeline;

pub use domain::{
    event::{SubscriptionState, SubscriptionStateChanged},
    feed::{
        Link, LinkTarget,
        entry::{Category as EntryCategory, EntryId},
    },
    subscription::{SubscriptionId, SubscriptionRequestId},
    timeline::{Filter as TimelineFilter, Timeline, TimelineAttrs, TimelineId, TimelineName},
};
pub use event::TimelineChangeEvent;
pub use page::{Connection, PageInfo, Pagination};
pub use registry::query::{Sort, SortDirection, SubscriptionSortKey};
pub use subscription::{
    CrawlPolicy, CrawlPolicyInput, FeedDetails, GraphqlFeedType, InvalidPollingInterval,
    PollingIntervalSeconds, PollingPolicy, PollingPolicyInput, SubscribeFeedInput,
    SubscribeFeedPayload, SubscribeOutcome, SubscriptionConnection, SubscriptionPayload,
    SubscriptionsRequest, UnsubscribeDisposition, UnsubscribeFeedPayload, UnsupportedFeedType,
};
pub use timeline::{
    CreateTimelineInput, CreateTimelinePayload, Entry, Feed, FeedMeta, SubscriptionMeta,
    TimelineChange, TimelineChangesPayload, TimelineEntriesRequest, TimelineEntryConnection,
};
