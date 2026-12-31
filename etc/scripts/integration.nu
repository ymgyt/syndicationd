def main [
  filter?: string
  ] {

  # When executing part of the test and specifying "delete" for unreferenced
  # the snapshots of the filtered test cases are deleted. 
  # Therefore, if a filter is specified, set it to "ignore".
  let unreferenced = if ($filter == null) {
    "warn"
  } else {
    "ignore"
  }
  let filter = if ($filter == null) { "" } else { $filter | into string}

  $env.RUST_LOG = "synd=info,synd_term=info,feed_workflow=info,synd_feed=warn,metrics=warn,tower_http=warn,info"
  $env.INSTA_OUTPUT = "diff"
  $env.INSTA_UPDATE = "new" 
  cd crates/synd_term
  (
    cargo insta test 
      --package synd-term
      --features "integration"
      --test feed_workflow
      --unreferenced $unreferenced
      --test-runner "nextest"
      --review
      --
      $filter
  )
}
