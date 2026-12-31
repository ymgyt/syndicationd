CREATE INDEX feed_subscription_feed_idx ON feed_subscription(feed_pk);

CREATE INDEX timeline_entry_visible_entry_idx
    ON timeline_entry(entry_id, timeline_id)
    WHERE deleted = 0;
