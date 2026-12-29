-- One HTTP attempt can finish before a feed exists.
CREATE TABLE crawl_result (
    job_id            TEXT PRIMARY KEY NOT NULL,
    url               TEXT NOT NULL,
    started_at        DATETIME NOT NULL,
    finished_at       DATETIME NOT NULL,
    if_none_match     TEXT,
    if_modified_since TEXT,
    response_json     TEXT CHECK (response_json IS NULL OR json_valid(response_json)),
    body_blob_pk      INTEGER REFERENCES blob(pk),
    failure_json      TEXT CHECK (failure_json IS NULL OR json_valid(failure_json)),
    CHECK (response_json IS NOT NULL OR failure_json IS NOT NULL),
    CHECK (body_blob_pk IS NULL OR (response_json IS NOT NULL AND failure_json IS NULL))
);

-- Completed requests leave crawl_request, but their attempts remain linked.
CREATE TABLE crawl_job_crawl_request (
    job_id     TEXT NOT NULL REFERENCES crawl_result(job_id),
    request_id BLOB NOT NULL,
    PRIMARY KEY (job_id, request_id)
);
