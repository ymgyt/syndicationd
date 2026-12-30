CREATE INDEX feed_subscription_order_idx
    ON feed_subscription(subscriber_id, subscribed_at, feed_id);
