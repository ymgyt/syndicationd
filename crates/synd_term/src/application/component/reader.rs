use super::Components;
use std::{cell::RefCell, sync::Arc};
use tuiframework::Component;

use ratatui::{
    layout::{Constraint, Layout},
    text::Line,
    widgets::{Paragraph, Widget as _, Wrap},
};
use synd_support::html::Article;
use url::Url;

use super::RenderContext;
use crate::{
    application::{Generation, RequestError, RequestKind, effects::Effects},
    command::{Command, ReaderCommand},
    event::{Event, EventKind},
    keymap::Layer,
    operation::Operation,
    reader::ArticleBody,
};

#[derive(Default)]
pub(super) struct ReaderComponent {
    generation: Generation,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Closed,
    Loading(Url),
    Ready {
        article: Arc<Article>,
        body: Box<RefCell<ArticleBody>>,
    },
    Failed(String),
}

impl ReaderComponent {
    pub(super) fn apply_command(&mut self, command: ReaderCommand, effects: &mut Effects) {
        match command {
            ReaderCommand::Open(url) => {
                self.generation.advance();
                self.state = State::Loading(url.clone());
                effects.operation(Operation::FetchArticle {
                    generation: self.generation,
                    url,
                });
                effects.push(crate::application::overlay::StackId::Entries);
            }
            ReaderCommand::Close => {
                self.state = State::Closed;
                effects.close();
            }
            ReaderCommand::Scroll(by) => {
                if let State::Ready { body, .. } = &mut self.state {
                    body.get_mut().scroll(by);
                }
            }
        }
    }
}

impl Component<Components> for ReaderComponent {
    fn apply_command(&mut self, command: Command, effects: &mut Effects) {
        if let Command::Reader(action) = command {
            self.apply_command(action, effects);
        }
    }

    fn subscribes(&self, event: &Event) -> bool {
        [
            EventKind::ArticleRequested,
            EventKind::ArticleFetched,
            EventKind::RequestCompleted,
        ]
        .contains(&EventKind::from(event))
    }

    fn apply_event(&mut self, event: &Event, effects: &mut Effects) {
        if let Event::ArticleRequested(url) = event {
            self.apply_command(ReaderCommand::Open(url.clone()), effects);
            return;
        }
        if matches!(self.state, State::Loading(_)) {
            match event {
                Event::ArticleFetched {
                    generation,
                    article,
                    ..
                } if *generation == self.generation => {
                    self.state = State::Ready {
                        article: Arc::clone(article),
                        body: Box::default(),
                    };
                }
                Event::RequestCompleted {
                    kind: RequestKind::FetchArticle { generation },
                    result: Err(RequestError::Article(error)),
                    ..
                } if *generation == self.generation => {
                    self.state = State::Failed(format!("{error:#}"));
                }
                _ => {}
            }
        }
    }

    fn key_layers(&self) -> &[Layer] {
        &[Layer::Reader]
    }

    fn render(&self, frame: &mut ratatui::Frame<'_>, cx: &RenderContext<'_>) {
        let buf = frame.buffer_mut();
        let area = cx.frame.full_screen_content;
        let [title_area, body_area] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)])
            .horizontal_margin(1)
            .areas(area);
        let title = match &self.state {
            State::Ready { article, .. } => article.title(),
            _ => "Reader",
        };
        Line::styled(title, cx.ui.theme.application_title).render(title_area, buf);
        match &self.state {
            State::Ready { article, body } => body.borrow_mut().render(article, body_area, buf),
            State::Loading(url) => Paragraph::new(format!("Loading {url}…"))
                .wrap(Wrap { trim: false })
                .render(body_area, buf),
            State::Failed(error) => Paragraph::new(error.as_str())
                .style(cx.ui.theme.error.message)
                .wrap(Wrap { trim: false })
                .render(body_area, buf),
            State::Closed => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::RequestId;

    #[test]
    fn a_late_result_cannot_replace_the_reopened_article() {
        let mut reader = ReaderComponent::default();
        let url = Url::parse("https://example.com/article").unwrap();
        let article = Article::new("Old article".into(), "Old article body.".into());
        reader.apply_command(ReaderCommand::Open(url.clone()), &mut Effects::default());
        let first = reader.generation;
        reader.apply_command(ReaderCommand::Close, &mut Effects::default());
        reader.apply_command(ReaderCommand::Open(url), &mut Effects::default());
        let request_id = RequestId::new(1);
        reader.apply_event(
            &Event::ArticleFetched {
                request_id,
                generation: first,
                article: Arc::new(article),
            },
            &mut Effects::default(),
        );
        reader.apply_event(
            &Event::RequestCompleted {
                request_id,
                kind: RequestKind::FetchArticle { generation: first },
                result: Err(RequestError::Article(anyhow::anyhow!("old failure"))),
            },
            &mut Effects::default(),
        );
        assert!(matches!(reader.state, State::Loading(_)));

        reader.apply_event(
            &Event::RequestCompleted {
                request_id: RequestId::new(2),
                kind: RequestKind::FetchArticle {
                    generation: reader.generation,
                },
                result: Err(RequestError::Article(anyhow::anyhow!("publisher offline"))),
            },
            &mut Effects::default(),
        );
        assert!(
            matches!(reader.state, State::Failed(ref message) if message.contains("publisher offline"))
        );
    }
}
