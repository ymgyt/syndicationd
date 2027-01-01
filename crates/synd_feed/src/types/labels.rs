use domain::{
    labels::Labels,
    legacy::{Category, Requirement},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Labels a subscriber assigns to a feed subscription.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct SubscriptionLabels(Labels);

impl From<Labels> for SubscriptionLabels {
    fn from(labels: Labels) -> Self {
        Self(labels)
    }
}

impl SubscriptionLabels {
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: Value) -> Option<Value> {
        self.0.insert(key, value)
    }

    pub fn set_requirement(&mut self, requirement: Requirement) {
        self.insert(
            "requirement",
            requirement.to_string().to_ascii_lowercase().into(),
        );
    }

    pub fn set_category(&mut self, category: Category<'_>) {
        self.insert("category", category.into_inner().into_owned().into());
    }

    pub fn requirement(&self) -> Option<Requirement> {
        self.0.get("requirement")?.as_str()?.parse().ok()
    }

    pub fn category(&self) -> Option<Category<'static>> {
        Category::new(self.0.get("category")?.as_str()?.to_owned()).ok()
    }
}
