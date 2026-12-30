/// Software that generated the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generator {
    pub content: String,
    pub uri: Option<String>,
    pub version: Option<String>,
}
