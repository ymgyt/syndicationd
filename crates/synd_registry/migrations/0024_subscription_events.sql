-- The request survives fulfillment and identifies the original subscriber and URL.
-- A missing request fails the payload_json NOT NULL constraint.
UPDATE event_journal AS e
SET payload_json = (
    SELECT json_set(e.payload_json, '$.subscription',
        json_object('subscriber_id', r.subscriber_id, 'feed_url', r.url))
    FROM subscription_request AS r
    WHERE r.id = unhex(json_extract(e.payload_json, '$.request_id'), '-')
)
WHERE event_type = 'sub.subscription.requested';

-- A current subscription may be a later re-subscription to the same feed.
-- Use the journal timestamp as an approximation for historical events.
UPDATE event_journal
SET payload_json = json_set(payload_json, '$.subscribed_at', occurred_at)
WHERE event_type = 'sub.feed.subscribed';
