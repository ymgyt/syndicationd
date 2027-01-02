use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, resume_unwind},
    time::Duration,
};

use axum::{Router, routing::get};
use client::{Client, FeedUrl};
use daemon::{
    Executable, LaunchConfig, LaunchLog, RuntimeDatabase, Server, Session, State, server,
};
use futures_util::FutureExt as _;
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};

const TIMEOUT: Duration = Duration::from_secs(30);

/// Feed documents to serve for one isolated scenario.
#[derive(Default)]
pub struct TestCase {
    feeds: BTreeMap<&'static str, &'static str>,
}

/// A client session and the URLs of this scenario's feeds.
pub struct RunningTestCase {
    session: Session,
    urls: BTreeMap<&'static str, FeedUrl>,
}

impl TestCase {
    pub fn with_feed(mut self, name: &'static str, body: &'static str) -> Self {
        assert!(
            self.feeds.insert(name, body).is_none(),
            "duplicate feed: {name}"
        );
        self
    }

    /// Stops the daemon before propagating a scenario panic or timeout.
    pub async fn run(self, scenario: impl AsyncFnOnce(&RunningTestCase)) {
        let dir = tempfile::tempdir().expect("create test directory");
        let root = dir.path();
        let db = RuntimeDatabase::sqlite(root.join("synd.db"));
        let run = root.join("run");
        // A failed connection must never launch a second daemon or the test binary.
        let launch = LaunchConfig::new(
            Executable::path(root.join("unused")),
            LaunchLog::file(root.join("daemon.log")),
        );
        let daemon = daemon::Client::builder()
            .database(&db)
            .runtime_root(&run)
            .launch(launch)
            .build()
            .expect("configure daemon client");
        let (listener, router, urls) = self.bind_feeds().await;
        let server = Server::new(server::Config::new(db, run));
        let mut task = tokio::spawn(server.serve());

        let session = tokio::select! {
            result = &mut task => panic!("daemon exited during startup: {result:?}"),
            result = timeout(TIMEOUT, Self::connect(&daemon)) => result.expect("daemon startup timed out"),
        };
        let case = RunningTestCase { session, urls };
        let result = AssertUnwindSafe(async {
            tokio::select! {
                result = axum::serve(listener, router) => panic!("feed server stopped: {result:?}"),
                result = timeout(TIMEOUT, scenario(&case)) => result.expect("scenario timed out"),
            }
        })
        .catch_unwind()
        .await;

        let closed = case.session.close().await;
        let stopped = daemon.shutdown().await;
        let joined = timeout(TIMEOUT, task).await;
        if let Err(panic) = result {
            resume_unwind(panic);
        }
        closed.expect("close session");
        stopped.expect("request daemon shutdown");
        joined
            .expect("daemon shutdown timed out")
            .expect("daemon panicked")
            .expect("serve daemon");
    }

    async fn connect(daemon: &daemon::Client) -> Session {
        // acquire_session starts a process if the endpoint isn't ready yet.
        loop {
            let status = daemon.inspect().await.expect("inspect test daemon");
            if status.state() == State::Running {
                return daemon.acquire_session().await.expect("open test session");
            }
            sleep(Duration::from_millis(10)).await;
        }
    }

    async fn bind_feeds(self) -> (TcpListener, Router, BTreeMap<&'static str, FeedUrl>) {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind feed server");
        let address = listener.local_addr().unwrap();
        let mut router = Router::new();
        let mut urls = BTreeMap::new();
        for (index, (name, body)) in self.feeds.into_iter().enumerate() {
            let path = format!("/{index}");
            router = router.route(&path, get(move || async move { body }));
            urls.insert(
                name,
                FeedUrl::parse(&format!("http://{address}{path}")).unwrap(),
            );
        }
        (listener, router, urls)
    }
}

impl RunningTestCase {
    pub fn client(&self) -> &Client {
        self.session.client()
    }

    pub fn feed_url(&self, name: &str) -> FeedUrl {
        self.urls
            .get(name)
            .unwrap_or_else(|| panic!("unknown feed: {name}"))
            .clone()
    }
}
