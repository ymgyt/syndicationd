# synd-html

`DefaultHtmlConverter` implements `ExcerptGenerator` for inline feed content
and `HtmlConverter` for publisher pages. `fetch::ArticleFetcher` downloads a page
and passes its final URL to the converter so relative links resolve correctly
after redirects.
