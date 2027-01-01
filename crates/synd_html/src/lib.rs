//! Convert feed text to excerpts and publisher pages to readable articles.

use std::error::Error;

use bon::Builder;
use dom_query::Document;
use dom_smoothie::Readability;
use domain::feed::entry::{Content, ExcerptGenerator};
use unicode_segmentation::UnicodeSegmentation as _;
use unicode_width::UnicodeWidthStr as _;
use url::Url;

pub mod fetch;

/// Extracts readable articles from fetched publisher pages.
pub trait HtmlConverter: Send + Sync {
    /// Extract the publisher's article title and Markdown, resolving links against the final URL.
    fn extract_article(&self, request: ArticleRequest<'_>) -> Result<Article, HtmlConvError>;
}

#[derive(Debug, thiserror::Error)]
pub enum HtmlConvError {
    /// The article contains no readable text.
    #[error("no readable text")]
    NoReadableText,
    /// The underlying converter failed. Its error is available via `Error::source`.
    #[error("could not convert HTML")]
    Conversion(#[source] Box<dyn Error + Send + Sync>),
}

#[derive(Debug, Builder)]
pub struct ArticleRequest<'a> {
    html: &'a str,
    /// Final response URL, used to resolve relative links in the page.
    base_url: &'a Url,
}

impl<'a> ArticleRequest<'a> {
    pub fn html(&self) -> &'a str {
        self.html
    }

    pub fn base_url(&self) -> &'a Url {
        self.base_url
    }
}

#[derive(Debug)]
pub struct Article {
    title: String,
    markdown: String,
}

impl Article {
    pub fn new(title: String, markdown: String) -> Self {
        Self { title, markdown }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    pub fn into_markdown(self) -> String {
        self.markdown
    }
}

/// Generates plain-text excerpts from HTML and text using a Unicode display width limit.
#[derive(Debug)]
pub struct DefaultExcerptGenerator {
    max_unicode_width: usize,
}

impl DefaultExcerptGenerator {
    pub const fn new(max_unicode_width: usize) -> Self {
        Self { max_unicode_width }
    }
}

impl ExcerptGenerator for DefaultExcerptGenerator {
    /// A readable body yields an empty string if its first grapheme exceeds the width.
    fn generate(&self, content: &Content) -> Option<String> {
        let body = content.body.as_deref()?;
        let media_type = content
            .content_type
            .split(';')
            .next()?
            .trim()
            .parse::<mime::Mime>()
            .ok()?;
        let formatted;
        let text = match media_type.essence_str() {
            "text/html" | "application/xhtml" | "application/xhtml+xml" => {
                let document = Document::fragment(body);
                document.select("head, script, style, template").remove();
                formatted = document.formatted_text();
                formatted.as_ref()
            }
            _ if media_type.type_() == mime::TEXT => body,
            _ => return None,
        };
        if text.trim().is_empty() {
            return None;
        }
        let text = prefix_with_width(text.trim_matches(['\r', '\n']), self.max_unicode_width);
        Some(text.to_owned())
    }
}

#[derive(Debug, Default)]
pub struct DefaultHtmlConverter;

impl HtmlConverter for DefaultHtmlConverter {
    fn extract_article(&self, request: ArticleRequest<'_>) -> Result<Article, HtmlConvError> {
        let base_url = request.base_url.as_str();
        let article = Readability::new(request.html, Some(base_url), None)
            .and_then(Readability::extract)
            .map_err(|source| HtmlConvError::Conversion(Box::new(source)))?;
        let markdown = article.root().md(None);
        if markdown.trim().is_empty() {
            return Err(HtmlConvError::NoReadableText);
        }
        let title = article.metadata.title.trim();
        let title = if title.is_empty() { base_url } else { title };
        Ok(Article::new(title.to_owned(), markdown.into()))
    }
}

fn prefix_with_width(text: &str, max_width: usize) -> &str {
    if max_width == 0 {
        return "";
    }
    let mut width = 0;
    for (start, grapheme) in text.grapheme_indices(true) {
        width += grapheme.width();
        if width > max_width {
            // Ligatures such as Arabic Lam-Alef can occupy one column across two graphemes.
            width = text[..start + grapheme.len()].width();
            if width > max_width {
                return &text[..start];
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_graphemes_and_measures_ligatures_across_grapheme_boundaries() {
        for (body, width, expected) in [
            ("か\u{3099}👩‍💻!", 3, "か\u{3099}"),
            ("لا!", 1, "لا"),
            ("あ", 0, ""),
        ] {
            let content = Content {
                content_type: "text/plain".into(),
                body: Some(body.into()),
                src: None,
            };
            assert_eq!(
                DefaultExcerptGenerator::new(width)
                    .generate(&content)
                    .as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn article_links_resolve_against_the_publisher_page() {
        let url = Url::parse("https://example.org/journal/issue/").unwrap();
        let request = ArticleRequest::builder()
            .html(
                r#"<article><p>The release is available now. Read the
            <a href="../notes">release notes</a> for the details.</p></article>"#,
            )
            .base_url(&url)
            .build();
        let article = DefaultHtmlConverter.extract_article(request).unwrap();
        assert!(
            article
                .markdown()
                .contains("[release notes](https://example.org/journal/notes)")
        );
    }
}
