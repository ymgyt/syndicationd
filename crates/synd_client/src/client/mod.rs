use std::time::Duration;
#[cfg(unix)]
use std::{path::Path, path::PathBuf};

use url::Url;

use crate::SyndApiError;

mod daemon;
mod events;
mod graphql;
mod session;
mod tls;

pub use events::EventWatch;
use tls::ClientTls;

#[derive(Debug, Clone)]
pub struct ClientOptions {
    timeout: Duration,
    user_agent: String,
    tls: ClientTls,
}

impl ClientOptions {
    pub fn new(timeout: Duration, user_agent: impl Into<String>) -> Self {
        Self {
            timeout,
            user_agent: user_agent.into(),
            tls: ClientTls::default(),
        }
    }

    pub fn with_root_certificate_pem(mut self, pem: &[u8]) -> Result<Self, SyndApiError> {
        self.tls.add_root_certificate_pem(pem)?;
        Ok(self)
    }

    #[must_use]
    pub fn danger_accept_invalid_certs(mut self, accept: bool) -> Self {
        self.tls.accept_invalid_certificates(accept);
        self
    }
}

/// Client for the syndicationd API.
#[derive(Clone)]
pub struct Client {
    #[expect(clippy::struct_field_names)]
    client: reqwest::Client,
    endpoint: Url,
    event_transport: EventTransport,
}

#[derive(Clone)]
enum EventTransport {
    Tcp {
        connector: Option<tokio_tungstenite::Connector>,
    },
    #[cfg(unix)]
    Unix { socket_path: PathBuf },
}

impl Client {
    pub fn new(endpoint: Url, options: ClientOptions) -> Result<Self, SyndApiError> {
        endpoint.join("/")?;
        let connector = options.tls.websocket_connector()?;
        let client = Self::builder(options)?
            .build()
            .map_err(SyndApiError::BuildRequest)?;

        Ok(Self {
            client,
            endpoint,
            event_transport: EventTransport::Tcp { connector },
        })
    }

    #[cfg(unix)]
    pub fn new_unix(
        socket_path: impl AsRef<Path>,
        options: ClientOptions,
    ) -> Result<Self, SyndApiError> {
        let socket_path = socket_path.as_ref().to_path_buf();
        let client = Self::builder(options)?
            .unix_socket(socket_path.clone())
            .build()
            .map_err(SyndApiError::BuildRequest)?;

        Ok(Self {
            client,
            endpoint: Url::parse("http://localhost")?,
            event_transport: EventTransport::Unix { socket_path },
        })
    }

    fn builder(options: ClientOptions) -> Result<reqwest::ClientBuilder, SyndApiError> {
        let ClientOptions {
            timeout,
            user_agent,
            tls,
        } = options;
        let builder = reqwest::ClientBuilder::new()
            .user_agent(user_agent)
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(10));
        tls.configure_http(builder)
    }
}
