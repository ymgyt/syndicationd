//! Subscription label conventions used by the CLI and TUI.

use std::{
    borrow::Cow,
    fmt::{self, Display},
    str::FromStr,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::labels::Labels;

/// Interprets the category and requirement keys used by existing subscriptions.
pub trait LabelsExt {
    fn set_requirement(&mut self, requirement: Requirement);
    fn set_category(&mut self, category: Category<'_>);
    fn requirement(&self) -> Option<Requirement>;
    fn category(&self) -> Option<Category<'static>>;
}

impl LabelsExt for Labels {
    fn set_requirement(&mut self, requirement: Requirement) {
        self.insert(
            "requirement",
            requirement.to_string().to_ascii_lowercase().into(),
        );
    }

    fn set_category(&mut self, category: Category<'_>) {
        self.insert("category", category.into_inner().into_owned().into());
    }

    fn requirement(&self) -> Option<Requirement> {
        self.get("requirement")?.as_str()?.parse().ok()
    }

    fn category(&self) -> Option<Category<'static>> {
        Category::new(self.get("category")?.as_str()?.to_owned()).ok()
    }
}

#[derive(Error, Debug, PartialEq, Eq)]
pub enum CategoryError {
    #[error("not empty validation is violated")]
    NotEmptyViolated,
    #[error("len max validation is violated")]
    LenMaxViolated,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Category<'a>(Cow<'a, str>);

impl<'a> Category<'a> {
    /// Maximum length of a category name in UTF-8 bytes.
    pub const MAX_LEN: usize = 30;
    pub fn new(c: impl Into<Cow<'a, str>>) -> Result<Self, CategoryError> {
        let c = c.into().trim().to_ascii_lowercase();

        match c.len() {
            0 => return Err(CategoryError::NotEmptyViolated),
            n if n > Self::MAX_LEN => return Err(CategoryError::LenMaxViolated),
            _ => {}
        }

        Ok(Self(c.into()))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    pub fn into_inner(self) -> Cow<'a, str> {
        self.0
    }
}

impl<'s> TryFrom<&'s str> for Category<'s> {
    type Error = CategoryError;

    fn try_from(value: &'s str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl Display for Category<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.0.as_ref())
    }
}

/// `Requirement` expresses how important the feed is
/// using an analogy to [RFC2119](https://datatracker.ietf.org/doc/html/rfc2119)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub enum Requirement {
    /// `Must` indicates it must be read
    Must = 2,
    /// `Should` suggests it should be read unless there is a special reason not to
    Should = 1,
    /// `May` implies it is probably worth reading
    May = 0,
}

impl FromStr for Requirement {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            _ if s.eq_ignore_ascii_case("MUST") => Ok(Requirement::Must),
            _ if s.eq_ignore_ascii_case("SHOULD") => Ok(Requirement::Should),
            _ if s.eq_ignore_ascii_case("MAY") => Ok(Requirement::May),
            _ => Err("invalid requirement, should be one of ['must', 'should', 'may']"),
        }
    }
}

impl<'a> TryFrom<&'a str> for Requirement {
    type Error = &'static str;

    fn try_from(s: &'a str) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl Display for Requirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Requirement::Must => f.pad("MUST"),
            Requirement::Should => f.pad("SHOULD"),
            Requirement::May => f.pad("MAY"),
        }
    }
}

impl Requirement {
    #[must_use]
    pub fn up(self) -> Self {
        Requirement::from_num((self as isize).saturating_add(1))
    }

    #[must_use]
    pub fn down(self) -> Self {
        #[allow(clippy::match_same_arms)]
        let n = self as isize;
        Requirement::from_num(n.saturating_sub(1))
    }

    pub fn is_satisfied(self, condition: Requirement) -> bool {
        (self as isize) >= (condition as isize)
    }

    fn from_num(n: isize) -> Self {
        match n {
            2.. => Requirement::Must,
            1 => Requirement::Should,
            _ => Requirement::May,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_spec() {
        assert_eq!(Category::new(""), Err(CategoryError::NotEmptyViolated));
        assert_eq!(
            Category::new("a".repeat(Category::MAX_LEN + 1)),
            Err(CategoryError::LenMaxViolated)
        );

        assert!(Category::new("a".repeat(Category::MAX_LEN) + "  ").is_ok(),);

        assert_eq!(
            Category::new("rust").unwrap().into_inner(),
            format!("{}", Category::new("rust").unwrap()),
        );
    }

    #[test]
    fn parse() {
        assert_eq!("must".parse(), Ok(Requirement::Must));
        assert_eq!("should".parse(), Ok(Requirement::Should));
        assert_eq!("may".parse(), Ok(Requirement::May));
        assert!("unexpected".parse::<Requirement>().is_err());
    }
}
