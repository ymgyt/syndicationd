use bon::Builder;
use domain::{
    Entry, Feed,
    feed::FeedUrl,
    labels::Labels,
    subscription::{
        CrawlPolicy, SubscribeOutcome, Subscription, SubscriptionAttrs, SubscriptionId,
        SubscriptionRequestId,
    },
};
use registry::query::{Sort, SubscriptionSortKey, SubscriptionsCondition};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use serde_json::Value;
use stdx::time::Time;

use super::{Connection, Pagination};

/// Page through established subscriptions in the requested order.
#[derive(Debug, Builder, Serialize)]
pub struct ListSubscriptionsInput {
    condition: Option<SubscriptionsCondition>,
    sort: Sort<SubscriptionSortKey>,
    #[builder(default)]
    #[serde(flatten)]
    pagination: Pagination,
}

pub type ListSubscriptionsOutput = Connection<SubscriptionPayload>;

/// A subscription with its feed details and a page of recent entries.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct SubscriptionPayload {
    pub subscription: Subscription,
    pub feed: Feed,
    pub entries: Connection<Entry>,
}

impl<'de> Deserialize<'de> for SubscriptionPayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields {
            id: SubscriptionId,
            subscribed_at: Time,
            labels: Labels,
            crawl_policy: CrawlPolicy,
            feed: FeedFields,
        }

        #[derive(Deserialize)]
        struct FeedFields {
            #[serde(flatten)]
            feed: Feed,
            entries: Connection<Entry>,
        }

        let fields = Fields::deserialize(deserializer)?;
        let FeedFields { feed, entries } = fields.feed;
        Ok(Self {
            subscription: Subscription {
                id: fields.id,
                subscribed_at: fields.subscribed_at,
                attrs: SubscriptionAttrs {
                    labels: fields.labels,
                    crawl_policy: fields.crawl_policy,
                },
                feed_id: feed.id(),
            },
            feed,
            entries,
        })
    }
}

/// Feed URL and settings for a subscription request.
#[derive(Debug, Builder, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SubscribeInput {
    /// HTTP or HTTPS feed URL.
    url: FeedUrl,
    /// Labels as a JSON object. Defaults to an empty object.
    #[serde(default)]
    #[builder(default)]
    labels: Labels,
    /// Omit to use the server's default crawl policy. Every requires positive whole seconds (secs >= 1, nanos = 0).
    #[serde(default, deserialize_with = "deserialize_crawl_policy")]
    crawl_policy: Option<CrawlPolicy>,
}

impl SubscribeInput {
    pub fn url(&self) -> &FeedUrl {
        &self.url
    }

    pub fn labels(&self) -> &Labels {
        &self.labels
    }

    pub fn crawl_policy(&self) -> Option<CrawlPolicy> {
        self.crawl_policy
    }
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
            "crawl_policy and crawl_policy.polling must be objects",
        ));
    }
    CrawlPolicy::deserialize(policy)
        .map(Some)
        .map_err(D::Error::custom)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct SubscribeOutput {
    pub url: FeedUrl,
    pub outcome: SubscribeOutcome,
}

impl SubscribeOutput {
    /// Validates the flat subscription fields returned by GraphQL.
    pub(crate) fn deserialize_graphql<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "disposition", rename_all = "SCREAMING_SNAKE_CASE")]
        enum Fields {
            Requested {
                url: FeedUrl,
                request_id: SubscriptionRequestId,
                requested_at: Time,
            },
            Unchanged {
                url: FeedUrl,
                request_id: Value,
                requested_at: Value,
            },
        }

        Ok(match Fields::deserialize(deserializer)? {
            Fields::Requested {
                url,
                request_id,
                requested_at,
            } => Self {
                url,
                outcome: SubscribeOutcome::Requested {
                    request_id,
                    requested_at,
                },
            },
            Fields::Unchanged {
                url,
                request_id: Value::Null,
                requested_at: Value::Null,
            } => Self {
                url,
                outcome: SubscribeOutcome::Unchanged,
            },
            Fields::Unchanged { .. } => {
                return Err(D::Error::custom(
                    "UNCHANGED requires null request_id and requested_at",
                ));
            }
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeFeedOutput {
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
