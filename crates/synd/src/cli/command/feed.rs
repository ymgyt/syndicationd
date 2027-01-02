use std::io::{self, Write as _};

use anyhow::ensure;
use clap::{Args, Subcommand};
use client::{
    FeedUrl,
    payload::{
        ListSubscriptionsInput, Pagination, SubscribeInput, SubscribeOutcome, SubscriptionSortKey,
        SubscriptionsCondition,
    },
};
use domain::labels::Labels;
use domain::legacy::{self, LabelsExt, Requirement};

use crate::config::ConfigResolver;

use super::{export::ExportCommand, import::ImportCommand};

/// Manage feeds
#[derive(Args, Debug)]
pub struct FeedCommand {
    #[command(subcommand)]
    command: FeedSubcommand,
}

#[derive(Subcommand, Debug)]
enum FeedSubcommand {
    Import(ImportCommand),
    Export(ExportCommand),
    Subscribe(SubscribeCommand),
    Unsubscribe(UnsubscribeCommand),
}

impl FeedCommand {
    pub async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        match self.command {
            FeedSubcommand::Import(import) => import.run(config).await,
            FeedSubcommand::Export(export) => export.run(config).await,
            FeedSubcommand::Subscribe(subscribe) => subscribe.run(config).await,
            FeedSubcommand::Unsubscribe(unsubscribe) => unsubscribe.run(config).await,
        }
    }
}

/// Subscribe to a feed
#[derive(Args, Debug)]
struct SubscribeCommand {
    /// Feed URL
    #[arg(long)]
    url: String,
    /// Feed category
    #[arg(long)]
    category: Option<String>,
    /// Feed requirement: must, should, or may
    #[arg(long)]
    requirement: Option<String>,
}

impl SubscribeCommand {
    async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        let input = self.input()?;
        let url = input.url().clone();
        let response = config
            .daemon_client()?
            .with_session(async |client| client.subscribe(input).await.map_err(anyhow::Error::from))
            .await?;
        let mut stdout = io::stdout().lock();
        match response.outcome {
            SubscribeOutcome::Requested { .. } => writeln!(stdout, "{url} subscription requested."),
            SubscribeOutcome::Unchanged => writeln!(stdout, "{url} subscription unchanged."),
        }?;
        Ok(())
    }

    fn input(self) -> anyhow::Result<SubscribeInput> {
        let Self {
            url,
            category,
            requirement,
        } = self;
        let url = FeedUrl::parse(&url)?;
        let mut labels = Labels::default();
        if let Some(category) = category {
            labels.set_category(legacy::Category::new(category)?);
        }
        if let Some(requirement) = requirement {
            labels.set_requirement(
                requirement
                    .parse::<Requirement>()
                    .map_err(anyhow::Error::msg)?,
            );
        }

        Ok(SubscribeInput::builder().url(url).labels(labels).build())
    }
}

/// Unsubscribe from a feed
#[derive(Args, Debug)]
struct UnsubscribeCommand {
    /// Feed URL
    #[arg(long)]
    url: String,
}

impl UnsubscribeCommand {
    async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        let url = FeedUrl::parse(&self.url)?;
        let request = ListSubscriptionsInput::builder()
            .condition(
                SubscriptionsCondition::builder()
                    .feed_urls(vec![url.clone()])
                    .build(),
            )
            .sort(SubscriptionSortKey::SubscribedAt.asc())
            .pagination(Pagination::first(1))
            .build();
        let message = config
            .daemon_client()?
            .with_session(async |client| -> anyhow::Result<&'static str> {
                let page = client.list_subscriptions(request).await?;
                ensure!(
                    !page.page_info.has_next_page,
                    "multiple subscriptions match {url}"
                );
                let Some(payload) = page.nodes.first() else {
                    return Ok("not subscribed");
                };
                match client.unsubscribe(payload.subscription.id).await {
                    Ok(()) => Ok("unsubscribed"),
                    Err(error) if error.is_not_subscribed() => {
                        Ok("original subscription already removed")
                    }
                    Err(error) => Err(error.into()),
                }
            })
            .await?;
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{url} {message}.")?;
        Ok(())
    }
}
