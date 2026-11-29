pub(super) trait PageSizeExt {
    fn with_lookahead(self) -> usize;
}

impl PageSizeExt for usize {
    fn with_lookahead(self) -> usize {
        self.saturating_add(1)
            .min(usize::try_from(i64::MAX).unwrap_or(usize::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_limit_fetches_one_extra_item() {
        assert_eq!(10usize.with_lookahead(), 11);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn sql_limit_saturates_when_the_extra_item_cannot_be_represented() {
        assert_eq!(
            usize::MAX.with_lookahead(),
            usize::try_from(i64::MAX).unwrap()
        );
    }
}
