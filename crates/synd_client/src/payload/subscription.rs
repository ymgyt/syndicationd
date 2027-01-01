use domain::{
    Entry,
    feed::{FeedId, FeedUrl, Generator, Link, Person},
    labels::Labels,
    subscription::{
        CrawlPolicy, Subscription, SubscriptionAttrs, SubscriptionId, SubscriptionRequestId,
    },
};
use feed::types::{FeedType, Time};
use registry::query::{Sort, SubscriptionSortKey};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use serde_json::Value;

use super::{Connection, Pagination};

/// Page through established subscriptions in the requested order.
#[derive(Debug, Serialize)]
pub struct SubscriptionsRequest {
    pub sort: Sort<SubscriptionSortKey>,
    #[serde(flatten)]
    pub pagination: Pagination,
}

pub type SubscriptionConnection = Connection<SubscriptionPayload>;

/// A subscription with its feed details and a page of recent entries.
#[derive(Debug, Clone)]
pub struct SubscriptionPayload {
    pub subscription: Subscription,
    pub feed: FeedDetails,
}

impl<'de> Deserialize<'de> for SubscriptionPayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            id: SubscriptionId,
            subscribed_at: Time,
            labels: Labels,
            crawl_policy: CrawlPolicy,
            feed: FeedDetails,
        }

        let fields = Fields::deserialize(deserializer)?;
        Ok(Self {
            subscription: Subscription {
                id: fields.id,
                subscribed_at: fields.subscribed_at,
                attrs: SubscriptionAttrs {
                    labels: fields.labels,
                    crawl_policy: fields.crawl_policy,
                },
                feed_id: fields.feed.id,
            },
            feed: fields.feed,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedDetails {
    pub id: FeedId,
    pub url: FeedUrl,
    #[serde(rename = "type")]
    pub feed_type: GraphqlFeedType,
    pub title: Option<String>,
    pub updated_at: Option<Time>,
    pub website_url: Option<String>,
    pub description: Option<String>,
    pub generator: Option<Generator>,
    pub entries: Connection<Entry>,
    pub links: Vec<Link>,
    pub authors: Vec<Person>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphqlFeedType {
    Atom,
    Json,
    Rss0,
    Rss1,
    Rss2,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported GraphQL feed type: {0}")]
pub struct UnsupportedFeedType(pub String);

impl TryFrom<GraphqlFeedType> for FeedType {
    type Error = UnsupportedFeedType;

    fn try_from(value: GraphqlFeedType) -> Result<Self, Self::Error> {
        match value {
            GraphqlFeedType::Atom => Ok(Self::Atom),
            GraphqlFeedType::Json => Ok(Self::JSON),
            GraphqlFeedType::Rss0 => Ok(Self::RSS0),
            GraphqlFeedType::Rss1 => Ok(Self::RSS1),
            GraphqlFeedType::Rss2 => Ok(Self::RSS2),
            GraphqlFeedType::Other(value) => Err(UnsupportedFeedType(value)),
        }
    }
}

impl<'de> Deserialize<'de> for GraphqlFeedType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "ATOM" => Self::Atom,
            "JSON" => Self::Json,
            "RSS0" => Self::Rss0,
            "RSS1" => Self::Rss1,
            "RSS2" => Self::Rss2,
            _ => Self::Other(value),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubscribeFeedInput {
    /// HTTP or HTTPS feed URL.
    pub url: FeedUrl,
    /// Labels as a JSON object. Defaults to an empty object.
    #[serde(default)]
    pub labels: Labels,
    /// Omit to use the server's default crawl policy. Every requires positive whole seconds (secs >= 1, nanos = 0).
    #[serde(default, deserialize_with = "deserialize_crawl_policy")]
    pub crawl_policy: Option<CrawlPolicy>,
}

fn deserialize_crawl_policy<'de, D>(deserializer: D) -> Result<Option<CrawlPolicy>, D::Error>
where
    D: Deserializer<'de>,
{
    let Some(policy) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    // Serde also accepts positional arrays for structs and adjacently tagged enums.
    if !policy.is_object() || !policy["polling"].is_object() {
        return Err(D::Error::custom(
            "crawlPolicy and crawlPolicy.polling must be objects",
        ));
    }
    CrawlPolicy::deserialize(policy)
        .map(Some)
        .map_err(D::Error::custom)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct SubscribeFeedPayload {
    pub url: FeedUrl,
    pub outcome: SubscribeOutcome,
}

impl SubscribeFeedPayload {
    /// Validates the flat subscription fields returned by GraphQL.
    pub(crate) fn deserialize_graphql<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let response = SubscribeFeedResponse::deserialize(deserializer)?;
        Self::try_from(response).map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SubscribeOutcome {
    Requested {
        #[cfg_attr(feature = "jsonschema", schemars(with = "String", extend("format" = "uuid")))]
        request_id: SubscriptionRequestId,
        #[cfg_attr(feature = "jsonschema", schemars(with = "String", extend("format" = "date-time")))]
        requested_at: Time,
    },
    Unchanged,
    Other(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubscribeFeedResponse {
    url: FeedUrl,
    disposition: String,
    request_id: Option<SubscriptionRequestId>,
    requested_at: Option<Time>,
}

impl TryFrom<SubscribeFeedResponse> for SubscribeFeedPayload {
    type Error = &'static str;

    fn try_from(response: SubscribeFeedResponse) -> Result<Self, Self::Error> {
        let outcome = match response.disposition.as_str() {
            "REQUESTED" => SubscribeOutcome::Requested {
                request_id: response
                    .request_id
                    .ok_or("missing requestId for REQUESTED")?,
                requested_at: response
                    .requested_at
                    .ok_or("missing requestedAt for REQUESTED")?,
            },
            "UNCHANGED" => SubscribeOutcome::Unchanged,
            _ => SubscribeOutcome::Other(response.disposition),
        };
        Ok(Self {
            url: response.url,
            outcome,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeFeedPayload {
    pub url: FeedUrl,
    pub disposition: UnsubscribeDisposition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsubscribeDisposition {
    Unsubscribed,
    Other(String),
}

impl<'de> Deserialize<'de> for UnsubscribeDisposition {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "UNSUBSCRIBED" => Self::Unsubscribed,
            _ => Self::Other(value),
        })
    }
}
