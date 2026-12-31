use crate::journal::RecordedEvents;

/// Result of a command transaction after DB state and journal have been committed.
pub(crate) struct HandledCommand<O> {
    pub output: O,
    pub recorded_events: RecordedEvents,
}

/// Runs one registry command from state load through transaction commit.
pub(crate) trait CommandHandler<C> {
    type Output;
    type Error;

    async fn handle(&self, command: C) -> Result<HandledCommand<Self::Output>, Self::Error>;
}
