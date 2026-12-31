use synd_domain::timeline::{CelSrc, Filter, TimelineName};

use super::{Timeline, TimelineId};
use crate::{
    cel::{CelCompiler, FilterCompileError},
    event::TimelineCreatedEvent,
};

/// Name and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateParams {
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}

impl Timeline {
    pub(super) async fn create(
        params: CreateParams,
        compiler: &CelCompiler,
    ) -> Result<(Self, TimelineCreatedEvent), FilterCompileError> {
        compiler.compile(&params.filter_expression).await?;
        let filter = Filter::new_unchecked(params.filter_expression);
        let timeline = Self {
            id: TimelineId::generate(),
            name: params.name,
            filter,
            last_seq: 0,
        };
        let event = TimelineCreatedEvent {
            timeline_id: timeline.id,
            name: timeline.name.clone(),
            filter: timeline.filter.clone(),
        };
        Ok((timeline, event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn create_validates_and_preserves_source() -> Result<(), FilterCompileError> {
        let compiler = CelCompiler::default();
        let params = |src: &str| CreateParams {
            name: "Rust".to_owned().into(),
            filter_expression: src.into(),
        };
        let source = "  'topic' in feed.labels && feed.labels.topic == 'rust'  ";
        let (timeline, _) = Timeline::create(params(source), &compiler).await?;
        assert_eq!(timeline.filter.expression().as_str(), source);
        assert!(Timeline::create(params("("), &compiler).await.is_err());
        Ok(())
    }
}
