pub(super) trait PageSizeExt {
    fn with_lookahead(self) -> usize;
}

impl PageSizeExt for usize {
    fn with_lookahead(self) -> usize {
        self.saturating_add(1)
            .min(usize::try_from(i64::MAX).unwrap_or(usize::MAX))
    }
}
