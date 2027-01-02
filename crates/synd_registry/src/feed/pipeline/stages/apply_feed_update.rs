use crate::{
    feed::FeedUpdate,
    feed::pipeline::{Ctx, Stage},
    journal::{InternalEvent, InternalEventKind, ProcessorResult},
};

pub(in crate::feed::pipeline) struct ApplyFeedUpdate;

impl Stage for ApplyFeedUpdate {
    type Input = FeedUpdate;
    type Output = Vec<InternalEvent>;

    async fn run(
        &self,
        update: FeedUpdate,
        ctx: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let events = update.events();
        let source = tracing::enabled!(tracing::Level::DEBUG).then(|| update.source.clone());
        ctx.tx.apply_feed_update(update).await?;
        if let Some(source) = source {
            let discovered = events
                .iter()
                .filter(|event| matches!(event.kind, InternalEventKind::EntryDiscovered(_)))
                .count();
            let changed = events.len() - discovered;
            tracing::debug!(feed_url = %source.feed_url, job_id = %source.crawl_job_id, discovered, changed, "feed state projected");
        }
        Ok(events)
    }
}
