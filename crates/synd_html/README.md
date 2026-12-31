# synd-html

`HtmlConverter` turns feed HTML into excerpts and extracts readable articles
from publisher pages. `fetch::ArticleFetcher` downloads a page and passes its
final URL to the converter so relative links resolve correctly after redirects.
