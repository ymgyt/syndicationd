use std::{fmt, sync::Arc, time::Duration};

use domain::feed::{FeedInner, FeedUrl, entry::EntryInner};
use feed_rs::{
    model::Feed,
    parser::{Builder, ParseFeedError},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::parse::split_feed;

pub type FeedParseResult<T> = std::result::Result<T, FeedParseError>;

/// Fetches an HTTP response without parsing the feed.
pub trait FetchFeedBody: Send + Sync {
    fn fetch_body(
        &self,
        request: FeedFetchRequest,
    ) -> impl Future<Output = FeedBodyFetchOutcome> + Send;
}

/// Request for fetching one feed URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedFetchRequest {
    pub url: FeedUrl,
    pub conditional: FeedConditionalFetch,
}

impl FeedFetchRequest {
    pub fn new(url: FeedUrl) -> Self {
        Self {
            url,
            conditional: FeedConditionalFetch::default(),
        }
    }

    #[must_use]
    pub fn with_conditional(mut self, conditional: FeedConditionalFetch) -> Self {
        self.conditional = conditional;
        self
    }
}

/// Values used to make a conditional HTTP fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedConditionalFetch {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// Low-level HTTP body fetch outcome.
#[derive(Debug, Clone)]
pub enum FeedBodyFetchOutcome {
    Fetched(FeedResponseBody),
    NotModified(FeedHttpResponse),
    BodyReadFailed(FeedBodyReadFailure),
    FetchFailed(FeedFetchFailure),
}

/// HTTP response metadata observed while fetching a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedHttpResponse {
    pub requested_url: FeedUrl,
    pub response_url: FeedUrl,
    pub status: FeedHttpStatus,
    pub headers: FeedResponseHeaders,
    pub fetched_at: Timestamp,
}

impl FeedHttpResponse {
    fn new(
        requested_url: FeedUrl,
        response_url: FeedUrl,
        status: FeedHttpStatus,
        headers: FeedResponseHeaders,
        fetched_at: Timestamp,
    ) -> Self {
        Self {
            requested_url,
            response_url,
            status,
            headers,
            fetched_at,
        }
    }

    pub fn is_success(&self) -> bool {
        self.status.is_success()
    }

    pub fn is_not_modified(&self) -> bool {
        self.status.as_u16() == 304
    }
}

/// HTTP status code for a feed response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedHttpStatus(u16);

impl FeedHttpStatus {
    pub fn new(status: u16) -> Self {
        Self(status)
    }

    pub fn as_u16(self) -> u16 {
        self.0
    }

    pub fn is_success(self) -> bool {
        (200..300).contains(&self.0)
    }
}

impl fmt::Display for FeedHttpStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Selected and raw HTTP response headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedResponseHeaders {
    pub raw: Vec<FeedHeader>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub retry_after: Option<String>,
}

impl FeedResponseHeaders {
    fn from_header_map(headers: &reqwest::header::HeaderMap) -> Self {
        Self {
            raw: headers
                .iter()
                .map(|(name, value)| {
                    FeedHeader::new(
                        name.as_str().to_owned(),
                        String::from_utf8_lossy(value.as_bytes()).into_owned(),
                    )
                })
                .collect(),
            content_type: header_value(headers, reqwest::header::CONTENT_TYPE),
            content_length: header_value(headers, reqwest::header::CONTENT_LENGTH)
                .and_then(|value| value.parse().ok()),
            etag: header_value(headers, reqwest::header::ETAG),
            last_modified: header_value(headers, reqwest::header::LAST_MODIFIED),
            retry_after: header_value(headers, reqwest::header::RETRY_AFTER),
        }
    }

    pub fn to_json_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.raw).expect("feed response headers serialize")
    }
}

/// One HTTP response header.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeedHeader {
    pub name: String,
    pub value: String,
}

impl FeedHeader {
    fn new(name: String, value: String) -> Self {
        Self { name, value }
    }
}

/// HTTP response body bytes for a feed fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedResponseBody {
    pub response: FeedHttpResponse,
    pub bytes: Vec<u8>,
}

impl FeedResponseBody {
    fn new(response: FeedHttpResponse, bytes: Vec<u8>) -> Self {
        Self { response, bytes }
    }
}

/// Body read failure after an HTTP response was observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedBodyReadFailure {
    pub response: FeedHttpResponse,
    pub failure: FeedFetchFailure,
}

/// Fetch failure classified for callers that need retry/error policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedFetchFailure {
    pub kind: FeedFetchFailureKind,
    pub message: String,
}

impl FeedFetchFailure {
    fn from_reqwest(err: &reqwest::Error) -> Self {
        let kind = if err.is_timeout() {
            FeedFetchFailureKind::Timeout
        } else if err.is_connect() {
            FeedFetchFailureKind::Connect
        } else if err.is_body() {
            FeedFetchFailureKind::Body
        } else if err.is_request() {
            FeedFetchFailureKind::Request
        } else {
            FeedFetchFailureKind::Other
        };

        Self {
            kind,
            message: err.to_string(),
        }
    }

    fn too_large(limit: usize) -> Self {
        Self {
            kind: FeedFetchFailureKind::TooLarge,
            message: format!("response size limit exceeded: {limit} bytes"),
        }
    }
}

impl fmt::Display for FeedFetchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for FeedFetchFailure {}

/// Coarse fetch failure kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedFetchFailureKind {
    Connect,
    Timeout,
    Request,
    Body,
    TooLarge,
    Unsupported,
    Other,
}

impl FeedFetchFailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Timeout => "timeout",
            Self::Request => "request",
            Self::Body => "body",
            Self::TooLarge => "too_large",
            Self::Unsupported => "unsupported",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for FeedFetchFailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Feed parse error classified for callers that need retry/error policy.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{kind}: {message}")]
pub struct FeedParseError {
    pub kind: FeedParseErrorKind,
    pub message: String,
}

impl From<ParseFeedError> for FeedParseError {
    fn from(err: ParseFeedError) -> Self {
        match err {
            ParseFeedError::ParseError(kind) => Self {
                kind: FeedParseErrorKind::InvalidFeed,
                message: kind.to_string(),
            },
            ParseFeedError::IoError(err) => Self {
                kind: FeedParseErrorKind::Io,
                message: err.to_string(),
            },
            ParseFeedError::JsonSerde(err) => Self {
                kind: FeedParseErrorKind::JsonFormat,
                message: err.to_string(),
            },
            ParseFeedError::JsonUnsupportedVersion(version) => Self {
                kind: FeedParseErrorKind::JsonUnsupportedVersion,
                message: version,
            },
            ParseFeedError::XmlReader(err) => Self {
                kind: FeedParseErrorKind::XmlFormat,
                message: err.to_string(),
            },
        }
    }
}

/// Coarse feed parse error kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedParseErrorKind {
    InvalidFeed,
    Io,
    JsonFormat,
    JsonUnsupportedVersion,
    XmlFormat,
}

impl FeedParseErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidFeed => "invalid_feed",
            Self::Io => "io",
            Self::JsonFormat => "json_format",
            Self::JsonUnsupportedVersion => "json_unsupported_version",
            Self::XmlFormat => "xml_format",
        }
    }
}

impl fmt::Display for FeedParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<T> FetchFeedBody for Arc<T>
where
    T: FetchFeedBody,
{
    async fn fetch_body(&self, request: FeedFetchRequest) -> FeedBodyFetchOutcome {
        self.as_ref().fetch_body(request).await
    }
}

/// Fetches HTTP bodies and parses feed documents.
#[derive(Clone)]
pub struct FeedService {
    http: reqwest::Client,
    buff_limit: usize,
}

impl FetchFeedBody for FeedService {
    async fn fetch_body(&self, request: FeedFetchRequest) -> FeedBodyFetchOutcome {
        FeedService::fetch_body(self, request).await
    }
}

impl FeedService {
    pub fn new(user_agent: &str, buff_limit: usize) -> Self {
        let http = reqwest::ClientBuilder::new()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap();

        Self { http, buff_limit }
    }

    pub async fn fetch_body(&self, request: FeedFetchRequest) -> FeedBodyFetchOutcome {
        use futures_util::StreamExt;

        let mut request_builder = self.http.get(url::Url::from(request.url.clone()));
        if let Some(etag) = &request.conditional.etag {
            request_builder = request_builder.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        if let Some(last_modified) = &request.conditional.last_modified {
            request_builder =
                request_builder.header(reqwest::header::IF_MODIFIED_SINCE, last_modified);
        }

        let response = match request_builder.send().await {
            Ok(response) => response,
            Err(err) => {
                return FeedBodyFetchOutcome::FetchFailed(FeedFetchFailure::from_reqwest(&err));
            }
        };

        let response_url = match FeedUrl::try_from(response.url().clone()) {
            Ok(url) => url,
            Err(err) => {
                return FeedBodyFetchOutcome::FetchFailed(FeedFetchFailure {
                    kind: FeedFetchFailureKind::Unsupported,
                    message: err.to_string(),
                });
            }
        };
        let response_meta = FeedHttpResponse::new(
            request.url,
            response_url,
            FeedHttpStatus::new(response.status().as_u16()),
            FeedResponseHeaders::from_header_map(response.headers()),
            Timestamp::now(),
        );

        if response_meta.is_not_modified() {
            return FeedBodyFetchOutcome::NotModified(response_meta);
        }

        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(err) => {
                    return FeedBodyFetchOutcome::BodyReadFailed(FeedBodyReadFailure {
                        response: response_meta,
                        failure: FeedFetchFailure::from_reqwest(&err),
                    });
                }
            };

            if bytes.len() + chunk.len() > self.buff_limit {
                return FeedBodyFetchOutcome::BodyReadFailed(FeedBodyReadFailure {
                    response: response_meta,
                    failure: FeedFetchFailure::too_large(self.buff_limit),
                });
            }

            bytes.extend(chunk);
        }

        FeedBodyFetchOutcome::Fetched(FeedResponseBody::new(response_meta, bytes))
    }

    /// Checks that the body parses as a feed without converting it to domain values.
    pub fn validate_body(url: &FeedUrl, body: impl std::io::Read) -> FeedParseResult<()> {
        Self::parse_document(url, body).map(drop)
    }

    /// Parses publisher fields before the registry assigns feed and article identities.
    pub fn parse_body(
        url: FeedUrl,
        body: impl std::io::Read,
    ) -> FeedParseResult<(FeedInner, Vec<EntryInner>)> {
        let feed = Self::parse_document(&url, body)?;
        Ok(split_feed(url, feed))
    }

    fn parse_document(url: &FeedUrl, body: impl std::io::Read) -> FeedParseResult<Feed> {
        Builder::new()
            .base_uri(Some(url.as_str()))
            // Preserve missing publisher IDs until the domain assigns article IDs.
            .id_generator(|_, _, _| String::new())
            .build()
            .parse(body)
            .map_err(FeedParseError::from)
    }
}

fn header_value(
    headers: &reqwest::header::HeaderMap,
    name: reqwest::header::HeaderName,
) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::assert_matches;
    use domain::feed::FeedType;
    use feed_rs::parser::ParseErrorKind;

    #[test]
    fn from_feed_rs_parse_feed_error() {
        assert_eq!(
            FeedParseError::from(ParseFeedError::ParseError(ParseErrorKind::NoFeedRoot)).kind,
            FeedParseErrorKind::InvalidFeed
        );
        assert_eq!(
            FeedParseError::from(ParseFeedError::IoError(std::io::Error::from(
                std::io::ErrorKind::UnexpectedEof
            )))
            .kind,
            FeedParseErrorKind::Io
        );
        assert_eq!(
            FeedParseError::from(ParseFeedError::JsonUnsupportedVersion("dummy".into())).kind,
            FeedParseErrorKind::JsonUnsupportedVersion
        );
    }

    #[test]
    fn rss2_entry_updated_uses_item_pub_date() {
        let (feed, entries) = FeedService::parse_body(
            FeedUrl::parse("https://example.com/rss.xml").unwrap(),
            br#"
                <rss version="2.0">
                    <channel>
                        <title>Example</title>
                        <link>https://example.com/</link>
                        <description>Example feed</description>
                        <lastBuildDate>Mon, 01 Jan 2024 00:00:00 +0000</lastBuildDate>
                        <item>
                            <title>Entry</title>
                            <link>https://example.com/entry</link>
                            <description>Entry body</description>
                            <author>alice@example.com</author>
                            <pubDate>Tue, 02 Jan 2024 03:04:05 +0000</pubDate>
                            <guid>https://example.com/entry</guid>
                        </item>
                    </channel>
                </rss>
                "#
            .as_slice(),
        )
        .unwrap();

        let entry = &entries[0];
        let feed_updated = "2024-01-01T00:00:00Z".parse().unwrap();
        let entry_published = "2024-01-02T03:04:05Z".parse().unwrap();

        assert_eq!(feed.feed_type, FeedType::Rss2);
        assert_eq!(feed.updated_at, Some(feed_updated));
        assert_eq!(entry.published_at, Some(entry_published));
        assert_eq!(entry.updated_at, Some(entry_published));
        let [author] = entry.authors.as_slice() else {
            panic!("expected one author")
        };
        assert_eq!(author.name, None);
        assert_eq!(author.email.as_deref(), Some("alice@example.com"));
        assert_eq!(
            entry.original_id.as_ref().unwrap().as_str(),
            "https://example.com/entry"
        );
    }

    #[test]
    fn parses_atom_feed_and_entry_fields() {
        let (feed, entries) = FeedService::parse_body(
            FeedUrl::parse("https://example.com/atom.xml").unwrap(),
            br#"
                <feed xmlns="http://www.w3.org/2005/Atom">
                    <title>Example</title>
                    <id>https://example.com/atom.xml</id>
                    <generator>Publisher</generator>
                    <category term="feed only"/>
                    <updated>2026-05-24T00:00:00Z</updated>
                    <entry>
                        <title>Native id entry</title>
                        <id>tag:example.com,2026:entry-1</id>
                        <author><name>Author</name></author>
                        <link href="https://example.com/entry" rel="alternate"/>
                        <summary>Entry summary</summary>
                        <content type="html">&lt;p&gt;Entry body&lt;/p&gt;</content>
                        <category term="AI, ML" scheme="https://example.com/topics" label="Research"/>
                        <updated>2026-05-24T00:00:00Z</updated>
                    </entry>
                </feed>
                "#
            .as_slice(),
        )
        .unwrap();

        assert_eq!(feed.feed_type, FeedType::Atom);
        assert_eq!(feed.title.unwrap().as_str(), "Example");
        assert_eq!(feed.generator.unwrap().content, "Publisher");
        let entry = &entries[0];
        assert_eq!(
            entry.original_id.as_ref().unwrap().as_str(),
            "tag:example.com,2026:entry-1"
        );
        assert_eq!(entry.authors[0].name.as_deref(), Some("Author"));
        assert_eq!(entry.links[0].href, "https://example.com/entry");
        let summary = entry.body.summary.as_ref().unwrap();
        assert_eq!(summary.content_type, "text/plain");
        assert_eq!(summary.body.as_deref(), Some("Entry summary"));
        let content = entry.body.content.as_ref().unwrap();
        assert_eq!(content.content_type, "text/html");
        assert_eq!(content.body.as_deref(), Some("<p>Entry body</p>"));
        assert_eq!(entry.categories.len(), 1);
        let category = entry.categories.first().unwrap();
        assert_eq!(category.term(), "AI, ML");
        assert_eq!(
            category.scheme.as_deref(),
            Some("https://example.com/topics")
        );
        assert_eq!(category.label.as_deref(), Some("Research"));
    }

    #[test]
    fn missing_atom_id_stays_absent() {
        let feed_url = FeedUrl::parse("https://example.com/atom.xml").unwrap();
        let source = br#"
            <feed xmlns="http://www.w3.org/2005/Atom">
                <title>Example</title>
                <id>https://example.com/atom.xml</id>
                <updated>2026-05-24T00:00:00Z</updated>
                <entry>
                    <title>Missing id entry</title>
                    <updated>2026-05-24T00:00:00Z</updated>
                </entry>
            </feed>
            "#;

        let (_, entries) = FeedService::parse_body(feed_url, source.as_slice()).unwrap();
        assert_eq!(entries[0].original_id, None);
    }

    #[test]
    fn parsing_keeps_entries_for_later_identification() {
        let (_, entries) = FeedService::parse_body(
            FeedUrl::parse("https://example.com/atom.xml").unwrap(),
            br#"
                <feed xmlns="http://www.w3.org/2005/Atom">
                    <title>Example</title>
                    <id>https://example.com/atom.xml</id>
                    <updated>2026-05-24T00:00:00Z</updated>
                    <entry>
                        <updated>2026-05-24T00:00:00Z</updated>
                    </entry>
                    <entry>
                        <title>Kept entry</title>
                        <updated>2026-05-24T00:00:00Z</updated>
                    </entry>
                </feed>
                "#
            .as_slice(),
        )
        .unwrap();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].original_id, None);
        assert_eq!(entries[0].title, None);
        assert_eq!(entries[1].title.as_ref().unwrap().as_str(), "Kept entry");
    }

    #[test]
    fn parse_invalid_feed_is_typed() {
        let err = FeedService::parse_body(
            FeedUrl::parse("https://example.com/feed.xml").unwrap(),
            b"".as_slice(),
        )
        .unwrap_err();

        assert_matches!(err.kind, FeedParseErrorKind::InvalidFeed);
    }
}
