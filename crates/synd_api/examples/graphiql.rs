use std::{io, net::Ipv4Addr};

use async_graphql::http::GraphiQLSource;
use async_graphql_axum::GraphQL;
use axum::{Router, response::Html, routing::get};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> io::Result<()> {
    let path = "/graphql";
    let page = Html(GraphiQLSource::build().endpoint(path).finish());
    let schema = GraphQL::new(synd_api::introspection_schema());
    let app = Router::new().route(path, get(page).post_service(schema));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 8000)).await?;
    println!("GraphiQL (schema only) http://localhost:8000{path}");
    axum::serve(listener, app).await
}
