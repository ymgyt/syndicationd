use std::collections::{HashMap, HashSet};

use synd_client::payload;
use synd_feed::types::Category;

use crate::{
    application::Populate,
    config::{Categories, Icon},
    types::{EntryExt, gh::Notification},
    ui::widgets::subscription::Subscription,
    ui::{
        self,
        widgets::filter::{Composable, FilterResult, Filterable},
    },
};

const LABELS: &[char] = &[
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z',
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FilterCategoryState {
    Active,
    Inactive,
}

impl FilterCategoryState {
    pub(super) fn toggle(self) -> Self {
        match self {
            FilterCategoryState::Active => FilterCategoryState::Inactive,
            FilterCategoryState::Inactive => FilterCategoryState::Active,
        }
    }
    pub(super) fn is_active(self) -> bool {
        self == FilterCategoryState::Active
    }
}

#[derive(Debug)]
pub(super) struct CategoryState {
    pub(super) label: char,
    pub(super) state: FilterCategoryState,
    pub(super) icon: Icon,
}

#[derive(Debug)]
pub(super) struct CategoriesState {
    // TODO: make private
    pub(super) categories: Vec<Category<'static>>,
    pub(super) state: HashMap<Category<'static>, CategoryState>,
}

impl CategoriesState {
    pub(super) fn new() -> Self {
        Self {
            categories: Vec::new(),
            state: HashMap::new(),
        }
    }

    pub(super) fn update(
        &mut self,
        config: &Categories,
        populate: Populate,
        categories: impl IntoIterator<Item = Category<'static>>,
    ) {
        let new = categories.into_iter().collect::<HashSet<_>>();
        let mut prev = self.categories.drain(..).collect::<HashSet<_>>();

        let mut new_categories = match populate {
            Populate::Replace => {
                let should_remove = prev.difference(&new);
                let should_create = new.difference(&prev);

                for c in should_remove {
                    self.state.remove(c);
                }
                for c in should_create {
                    self.state.insert(
                        c.clone(),
                        CategoryState {
                            label: ' ',
                            icon: config.icon(c).unwrap_or_else(|| ui::default_icon()).clone(),
                            state: FilterCategoryState::Active,
                        },
                    );
                }

                new.into_iter().collect::<Vec<_>>()
            }
            Populate::Append => {
                let should_create = new.difference(&prev);
                for c in should_create {
                    self.state.insert(
                        c.clone(),
                        CategoryState {
                            label: ' ',
                            icon: config.icon(c).unwrap_or_else(|| ui::default_icon()).clone(),
                            state: FilterCategoryState::Active,
                        },
                    );
                }

                prev.extend(new);
                prev.into_iter().collect::<Vec<_>>()
            }
        };

        new_categories.sort_unstable();
        self.categories = new_categories;
        self.assign_category_labels();
    }

    fn assign_category_labels(&mut self) {
        for (index, category) in self.categories.iter().enumerate() {
            let state = self.state.get_mut(category).expect("known category");
            state.label = LABELS.get(index).copied().unwrap_or(' ');
        }
    }
}

#[derive(Default, Clone, Debug)]
pub(crate) struct CategoryFilterer {
    state: HashMap<Category<'static>, FilterCategoryState>,
}

impl Composable for CategoryFilterer {}

impl CategoryFilterer {
    pub(crate) fn new(state: HashMap<Category<'static>, FilterCategoryState>) -> Self {
        Self { state }
    }

    fn filter_by_category(&self, category: &Category<'_>) -> FilterResult {
        match self.state.get(category) {
            Some(FilterCategoryState::Inactive) => FilterResult::Discard,
            _ => FilterResult::Use,
        }
    }
}

impl Filterable<payload::Entry> for CategoryFilterer {
    fn filter(&self, entry: &payload::Entry) -> super::FilterResult {
        self.filter_by_category(&entry.category())
    }
}

impl Filterable<payload::TimelineEntry> for CategoryFilterer {
    fn filter(&self, entry: &payload::TimelineEntry) -> super::FilterResult {
        self.filter(&entry.entry)
    }
}

impl Filterable<Subscription> for CategoryFilterer {
    fn filter(&self, feed: &Subscription) -> super::FilterResult {
        self.filter_by_category(&feed.category())
    }
}

impl Filterable<Notification> for CategoryFilterer {
    fn filter(&self, n: &Notification) -> super::FilterResult {
        if !self.state.is_empty()
            && n.categories()
                .filter_map(|c| self.state.get(c))
                .all(|state| !state.is_active())
        {
            FilterResult::Discard
        } else {
            FilterResult::Use
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserting_a_category_releases_labels_that_move_past_z() {
        let config = Categories::default_toml();
        let mut categories = CategoriesState::new();
        let initial = (0..26).map(|n| Category::new(format!("topic{n:02}")).unwrap());
        categories.update(&config, Populate::Replace, initial);
        let last = Category::new("topic25").unwrap();
        assert_eq!(categories.state[&last].label, 'z');
        categories.update(&config, Populate::Append, [Category::new("first").unwrap()]);
        assert_eq!(categories.state[&last].label, ' ');
        assert_eq!(
            categories.state[&Category::new("topic24").unwrap()].label,
            'z'
        );
    }
}
