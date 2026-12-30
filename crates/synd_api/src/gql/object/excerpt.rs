use async_graphql::{Enum, SimpleObject};
use synd_domain::feed::entry::Entry;
use synd_support::html::{ExcerptRequest, HtmlConvError, HtmlConverter};

#[derive(Clone, Copy, Enum, Eq, PartialEq)]
enum ExcerptSource {
    Summary,
    Content,
}

#[derive(SimpleObject)]
pub(super) struct EntryExcerpt {
    source: ExcerptSource,
    text: String,
}

impl EntryExcerpt {
    pub(super) fn from_entry(
        entry: &Entry,
        max_unicode_width: usize,
        converter: &dyn HtmlConverter,
    ) -> Result<Option<Self>, HtmlConvError> {
        let summary = entry.summary().map(|text| (ExcerptSource::Summary, text));
        let content = entry.content().map(|text| (ExcerptSource::Content, text));

        for (source, body) in summary.into_iter().chain(content) {
            let request = ExcerptRequest::builder()
                .content(body)
                .media_type("text/plain")
                .max_unicode_width(max_unicode_width)
                .build();
            let excerpt = match converter.excerpt(request) {
                Err(HtmlConvError::NoReadableText) => continue,
                result => result?,
            };
            return Ok(Some(Self {
                source,
                text: excerpt.into_text(),
            }));
        }
        Ok(None)
    }
}
