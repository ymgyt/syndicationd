use ratatui::{
    layout::Alignment,
    widgets::{Block, Paragraph, Widget},
};
use tuiframework::Component;

use super::{Components, RenderContext};
use crate::{
    application::effects::Effects,
    command::{Command, ShellCommand},
    keymap::Layer,
    operation::Operation,
    ui::{
        theme::{Palette, Theme},
        widgets::key_help,
    },
};

/// Draws the background and key hints and handles application-wide commands.
pub(in crate::application) struct ShellComponent {
    pub(in crate::application) theme: Theme,
}

impl ShellComponent {
    pub(super) fn new(theme: Theme) -> Self {
        Self { theme }
    }

    fn rotate_theme(&mut self) {
        let palette = match self.theme.name {
            "ferra" => Palette::solarized_dark(),
            "solarized_dark" => Palette::helix(),
            "helix" => Palette::dracula(),
            "dracula" => Palette::eldritch(),
            _ => Palette::ferra(),
        };
        self.theme = Theme::new(palette).with_background(self.theme.background);
    }
}

impl Component<Components> for ShellComponent {
    fn apply_command(&mut self, command: Command, effects: &mut Effects) {
        let Command::Shell(action) = command else {
            return;
        };
        match action {
            ShellCommand::Quit => effects.quit(),
            ShellCommand::RotateTheme => self.rotate_theme(),
            ShellCommand::ForceRedraw => {
                effects.operation(Operation::ForceRedrawTerminal);
            }
        }
    }

    fn render(&self, frame: &mut ratatui::Frame<'_>, cx: &RenderContext<'_>) {
        let buf = frame.buffer_mut();
        Block::new()
            .style(cx.ui.theme.base)
            .render(cx.frame.area, buf);
        let area = cx.frame.key_hints;
        let hints = key_help::line(cx.keymap, cx.layers, area.width);
        Paragraph::new(hints.style(cx.ui.theme.prompt.key_desc))
            .alignment(Alignment::Center)
            .style(cx.ui.theme.prompt.background)
            .render(area, buf);
    }

    fn key_layers(&self) -> &[Layer] {
        &[Layer::App, Layer::Global]
    }
}
