# Data model

## Feed

A feed has a URL that synd polls for new entries. The publisher supplies
the feed title.

## Entry

An entry is a single item in a feed. It can have a title, a link to the
article, and categories set by the publisher.

## Subscription

When you subscribe to a feed, you can set how often synd polls it and
assign labels to the subscription. Each label has a string key and a JSON value.

## Timeline

A timeline has a name and a filter expression. An entry belongs to the
timeline if the expression evaluates to `true`. The same entry can appear
in multiple timelines.

### Filter expressions

Timeline filters are written in [CEL](https://cel.dev/).

Example input

```json
{
  "feed": {
    "labels": {
      "topic": "rust"
    }
  },
  "entry": {
    "categories": [
      { "term": "release" }
    ]
  }
}
```

Filter expression

```cel
feed.labels.?topic.orValue('') == 'rust'
  || entry.categories.exists(c, c.term == 'rust')
```
