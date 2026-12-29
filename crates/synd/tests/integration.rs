#[cfg(feature = "integration")]
mod test {
    use std::time::Duration;

    use synd_term::{auth::Credential, key, test_support::screen::Screen};

    mod helper;
    use crate::test::helper::TestCase;

    mod auth_wiring {
        use super::*;

        #[tokio::test(flavor = "multi_thread")]
        async fn gh_device_flow() -> anyhow::Result<()> {
            helper::init_tracing();

            let mut application = TestCase::default().init_app().await?;
            let tx = application.input();

            application.wait_until_jobs_completed().await;
            tx.send(key!(enter));
            tokio::time::timeout(
                Duration::from_secs(10),
                application.run_until(|buffer| Screen::new(buffer).contains_text("UC123456")),
            )
            .await??;

            let screen = Screen::new(application.buffer());
            assert!(screen.contains_text("Login"));
            assert!(screen.contains_text("https://syndicationd.ymgyt.io/test"));
            assert!(screen.contains_text("UC123456"));

            Ok(())
        }
    }

    mod auth_errors {
        use super::*;

        #[tokio::test(flavor = "multi_thread")]
        async fn unauthorized() -> anyhow::Result<()> {
            let test_case = TestCase {
                terminal_col_row: (120, 30),
                ..Default::default()
            }
            .with_credential(Credential::Gh {
                access_token: synd_test::GITHUB_INVALID_TOKEN.to_owned(),
            });

            let mut application = test_case.init_app().await?;
            application.wait_until_jobs_completed().await;

            let screen = Screen::new(application.buffer());
            assert!(screen.contains_text("Login"));
            assert!(screen.contains_text("unauthorized. local feed API session is invalid"));

            Ok(())
        }
    }
}
