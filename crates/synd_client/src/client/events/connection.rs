use domain::event::Event;
use reqwest::header::{self, HeaderValue};
use tokio::net::TcpStream;
#[cfg(unix)]
use tokio::net::UnixStream;
#[cfg(unix)]
use tokio_tungstenite::client_async;
use tokio_tungstenite::{
    MaybeTlsStream, connect_async_tls_with_config,
    tungstenite::{client::IntoClientRequest as _, handshake::client::Request},
};
use url::Url;

use super::protocol::EventConnection;
use crate::SyndApiError;
use crate::client::{Client, EventTransport};

const EVENTS_PATH: &str = "/graphql/ws";

/// Active event watch over the client's configured transport.
pub struct EventWatch {
    connection: EventWatchConnection,
}

enum EventWatchConnection {
    Tcp(Box<EventConnection<MaybeTlsStream<TcpStream>>>),
    #[cfg(unix)]
    Unix(Box<EventConnection<UnixStream>>),
}

impl EventWatch {
    /// Receives the next domain event on this watch.
    pub async fn next_event(&mut self) -> Result<Event, SyndApiError> {
        match &mut self.connection {
            EventWatchConnection::Tcp(connection) => connection.next_event().await,
            #[cfg(unix)]
            EventWatchConnection::Unix(connection) => connection.next_event().await,
        }
    }
}

impl Client {
    /// Returns once the registry has registered the receiver, so callers can fetch missed changes.
    pub async fn watch_events(&self) -> Result<EventWatch, SyndApiError> {
        let request = self.event_request()?;
        match &self.event_transport {
            EventTransport::Tcp { connector } => {
                let (socket, _) =
                    connect_async_tls_with_config(request, None, false, connector.clone())
                        .await
                        .map_err(SyndApiError::WebSocket)?;
                Ok(EventWatch {
                    connection: EventWatchConnection::Tcp(Box::new(
                        EventConnection::establish(socket).await?,
                    )),
                })
            }
            #[cfg(unix)]
            EventTransport::Unix { socket_path } => {
                let stream = UnixStream::connect(socket_path).await.map_err(|error| {
                    SyndApiError::WebSocket(tokio_tungstenite::tungstenite::Error::Io(error))
                })?;
                let (socket, _) = client_async(request, stream)
                    .await
                    .map_err(SyndApiError::WebSocket)?;
                Ok(EventWatch {
                    connection: EventWatchConnection::Unix(Box::new(
                        EventConnection::establish(socket).await?,
                    )),
                })
            }
        }
    }

    fn event_request(&self) -> Result<Request, SyndApiError> {
        let mut request = self
            .graphql_ws_endpoint()?
            .as_str()
            .into_client_request()
            .map_err(SyndApiError::WebSocket)?;
        request.headers_mut().insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static("graphql-transport-ws"),
        );
        Ok(request)
    }

    fn graphql_ws_endpoint(&self) -> Result<Url, SyndApiError> {
        let mut url = self.endpoint.join(EVENTS_PATH)?;
        let scheme = match url.scheme() {
            "http" => "ws",
            "https" => "wss",
            scheme => {
                return Err(SyndApiError::UnsupportedWebSocketScheme {
                    scheme: scheme.to_owned(),
                });
            }
        };
        url.set_scheme(scheme)
            .map_err(|()| SyndApiError::SetWebSocketScheme)?;
        Ok(url)
    }
}
