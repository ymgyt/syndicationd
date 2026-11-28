use std::{sync::mpsc, thread, time::Duration};

use tracing::warn;
use update_informer::{Check, Version, registry};

const RELEASE_PACKAGE: &str = env!("CARGO_PKG_NAME");
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) async fn with_update_notice(
    command: impl Future<Output = anyhow::Result<()>>,
) -> anyhow::Result<()> {
    let check = ReleaseCheck::spawn();
    command.await?;
    check.print_notice_if_ready();
    Ok(())
}

struct ReleaseCheck {
    receiver: mpsc::Receiver<Option<Version>>,
}

impl ReleaseCheck {
    fn spawn() -> Self {
        let (sender, receiver) = mpsc::channel();

        if let Err(err) = thread::Builder::new()
            .name("release-check".to_owned())
            .spawn(move || {
                let _ = sender.send(check_latest_release());
            })
        {
            warn!("Failed to spawn release check: {err}");
        }

        Self { receiver }
    }

    fn print_notice_if_ready(self) {
        if let Ok(Some(new_version)) = self.receiver.try_recv() {
            println!("A new release of synd is available: v{CURRENT_VERSION} -> {new_version}");
        }
    }
}

fn check_latest_release() -> Option<Version> {
    let informer = update_informer::new(registry::Crates, RELEASE_PACKAGE, CURRENT_VERSION)
        .interval(Duration::from_hours(24))
        .timeout(Duration::from_secs(5));

    informer.check_version().ok().flatten()
}
