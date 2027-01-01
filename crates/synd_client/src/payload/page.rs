use serde::{Deserialize, Deserializer};

/// One page of nodes and the cursor state returned by GraphQL.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection<T> {
    pub nodes: Vec<T>,
    pub page_info: PageInfo,
}

/// Validated continuation state of a GraphQL connection page.
#[derive(Debug, Clone)]
pub enum PageInfo {
    Complete { end_cursor: Option<String> },
    More { next_cursor: String },
}

impl<'de> Deserialize<'de> for PageInfo {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PageInfoWire::deserialize(deserializer)?;
        match (wire.has_next_page, wire.end_cursor) {
            (false, end_cursor) => Ok(Self::Complete { end_cursor }),
            (true, Some(next_cursor)) => Ok(Self::More { next_cursor }),
            (true, None) => Err(serde::de::Error::custom(
                "page has a next page without an end cursor",
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfoWire {
    has_next_page: bool,
    end_cursor: Option<String>,
}
