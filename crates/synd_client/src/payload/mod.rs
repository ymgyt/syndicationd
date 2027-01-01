pub(crate) mod event;
mod page;
mod subscription;
mod timeline;

pub use domain::{
    feed::{
        Link, LinkTarget,
        entry::{Category as EntryCategory, EntryId},
    },
    subscription::{CrawlPolicy, PollingPolicy, SubscriptionId, SubscriptionRequestId},
    timeline::{Filter as TimelineFilter, Timeline, TimelineAttrs, TimelineId, TimelineName},
};
pub use event::TimelineChangeEvent;
pub use page::{Connection, PageInfo, Pagination};
pub use registry::query::{Sort, SortDirection, SubscriptionSortKey};
pub use subscription::{
    ListSubscriptionsInput, ListSubscriptionsOutput, SubscribeFeedInput, SubscribeFeedOutput,
    SubscribeOutcome, SubscriptionPayload, UnsubscribeDisposition, UnsubscribeFeedOutput,
};
pub use timeline::{
    CreateTimelineInput, CreateTimelineOutput, EntryPayload, ListTimelineChangesOutput,
    ListTimelineEntriesInput, ListTimelineEntriesOutput, TimelineChange,
};
