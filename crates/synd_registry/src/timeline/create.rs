use synd_domain::timeline::{CelSrc, TimelineName};

/// Name and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateParams {
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}
