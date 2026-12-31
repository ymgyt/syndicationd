use axum::{Router, routing::get};
use tokio::{net::TcpListener, task::JoinHandle};

mod feed;

pub fn spawn(listener: TcpListener) -> JoinHandle<std::io::Result<()>> {
    tokio::spawn(async move {
        let router = Router::new().route("/feed/{feed}", get(feed::feed));
        axum::serve(listener, router).await
    })
}
