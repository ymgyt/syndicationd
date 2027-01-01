use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, resume_unwind},
    time::Duration,
};

use axum::{Router, routing::get};
use client::{Client, FeedUrl};
use daemon::{
    Daemon, DaemonConfig, DaemonExecutable, DaemonLaunchConfig, DaemonLaunchLog, DaemonState,
    Runtime, RuntimeConfig, RuntimeDatabase, Session,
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
        let launch = DaemonLaunchConfig::new(
            DaemonExecutable::path(root.join("unused")),
            DaemonLaunchLog::file(root.join("daemon.log")),
        );
        let runtime = Runtime::try_new(RuntimeConfig::new(db.clone(), &run, launch))
            .expect("configure test runtime");
        let (listener, router, urls) = self.bind_feeds().await;
        let daemon = Daemon::new(DaemonConfig::new(db, run));
        let mut task = tokio::spawn(daemon.serve());

        let session = tokio::select! {
            result = &mut task => panic!("daemon exited during startup: {result:?}"),
            result = timeout(TIMEOUT, Self::connect(&runtime)) => result.expect("daemon startup timed out"),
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
        let stopped = runtime.daemon().shutdown().await;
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

    async fn connect(runtime: &Runtime) -> Session {
        // acquire_session starts a process if the endpoint isn't ready yet.
        loop {
            let status = runtime
                .daemon()
                .inspect()
                .await
                .expect("inspect test daemon");
            if status.state() == DaemonState::Running {
                return runtime.acquire_session().await.expect("open test session");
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
