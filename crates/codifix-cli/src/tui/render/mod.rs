// SPDX-License-Identifier: AGPL-3.0-or-later

// SPDX-License-Identifier: AGPL-3.0-or-later

use codifix_config::Profile;
use ratatui::{
    layout::{Constraint, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Tabs},
};

use super::{
    app::*,
    tabs::{
        TabRenderContext, activity::draw_activity_tab, agents::draw_agents_tab,
        automations::draw_automations_tab, embeddings::draw_embeddings_tab,
        errors::draw_errors_tab, memories::draw_memories_tab, project::draw_project_tab,
        query::draw_query_tab, resume::draw_resume_tab, review::draw_review_tab,
        skills::draw_skills_tab, watchers::draw_watchers_tab,
    },
    theme::{Theme, themed_block},
};

mod activity;
mod agents;
mod common;
mod errors;
mod help;
mod memories;
mod query;
mod status;
mod watchers;

pub(in crate::tui) use activity::*;
pub(in crate::tui) use agents::*;
pub(in crate::tui) use common::*;
pub(in crate::tui) use errors::*;
pub(in crate::tui) use help::*;
pub(in crate::tui) use memories::*;
pub(in crate::tui) use query::*;
pub(in crate::tui) use status::*;
pub(in crate::tui) use watchers::*;

pub(in crate::tui) fn draw(frame: &mut ratatui::Frame<'_>, app: &App) {
    frame.render_widget(
        Block::default().style(Style::default().bg(Theme::BACKGROUND)),
        frame.area(),
    );

    let companion = app.conversations.footer_companion();
    let chunks = split_root_area(
        frame.area(),
        footer_height(app.meta.profile, companion.is_some()),
    );

    let titles = VISIBLE_TABS
        .iter()
        .map(|tab| Line::from(tab.label()))
        .collect::<Vec<_>>();
    let profile = if app.meta.profile == Profile::Dev {
        " [dev]"
    } else {
        ""
    };
    let area = app
        .meta
        .area
        .as_ref()
        .map(|area| area.name.as_str())
        .unwrap_or("—");
    let identity = if frame.area().width >= 120 {
        app.meta
            .area
            .as_ref()
            .map(|area| format!(" · instance: {}", area.instance_id))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let context = Line::from(vec![
        Span::styled(
            format!("▸ Codifix{profile}"),
            Style::default()
                .fg(Theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(" · area: {area} · project: {}", app.project)),
        Span::styled(
            format!(" · ● {}", service_status_label(app)),
            Style::default().fg(service_status_color(app)),
        ),
        Span::raw(format!("{identity} · v{}", env!("CARGO_PKG_VERSION"))),
    ]);
    frame.render_widget(
        Paragraph::new(context).style(Style::default().fg(Theme::MUTED)),
        chunks[0],
    );
    let tabs = Tabs::new(titles)
        .select(app.active_tab.index())
        .divider(" ")
        .style(Style::default().fg(Theme::MUTED).bg(Theme::PANEL))
        .highlight_style(
            Style::default()
                .fg(Theme::SELECTION_FG)
                .bg(Theme::SELECTION_BG)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, chunks[1]);

    let control_line = if let InputMode::Search(buffer)
    | InputMode::Tag(buffer)
    | InputMode::Query(buffer) = &app.chrome.input_mode
    {
        let label = match &app.chrome.input_mode {
            InputMode::Search(_) => "Search",
            InputMode::Tag(_) => "Tag",
            _ => "Question",
        };
        Line::from(format!("{label}: {buffer}█ · Enter apply · Esc cancel"))
    } else if app.chrome.help.help_open {
        Line::from("Esc back · j/k scroll · PgUp/PgDn page · Home/End jump")
    } else {
        let local = match app.active_tab {
            TabKind::More => "↑/↓ j/k select · Enter open",
            TabKind::Memories if app.memories.memories_focus == MemoriesFocus::Detail => {
                "j/k read · Esc list · PgUp/PgDn page"
            }
            TabKind::Memories => "j/k select · Enter read · / filter · ? ask",
            TabKind::Activity => "j/k select · g brief · A audit",
            TabKind::Query => "Enter ask · j/k evidence · F6 focus · PgUp/PgDn read",
            TabKind::Review => "j/k select · y approve · n reject · p policy",
            TabKind::Conversations => {
                if app.conversations.my_inbox_selected() {
                    "Enter open · v view · i sign in · o sign out"
                } else if app.conversations.live_selected() {
                    "PgUp pause · End follow · / peer · m tasks · v Inbox"
                } else if app.conversations.exchange_open() {
                    "j/k scroll · m details · Esc tasks"
                } else {
                    "j/k select · Enter open · / peer · m live · v Inbox"
                }
            }
            TabKind::Jobs => "j/k select · Enter inspect · R retry",
            TabKind::Offline => "/ question · Enter search · r refresh",
            TabKind::Supervisor => "j/k scroll · r refresh · PgDn history",
            TabKind::Resume => "j/k scroll · r refresh",
            TabKind::Agents => "j/k select · PgUp/PgDn detail",
            TabKind::Errors => "j/k select · r refresh",
            TabKind::Project => "j/k scroll · r refresh",
            TabKind::Watchers => "j/k scroll · r refresh",
            TabKind::Skills => "j/k select · f filter · u repair",
            TabKind::Automations => "j/k select · PgUp/PgDn detail",
            TabKind::Embeddings => "j/k select · Enter toggle · c create",
        };
        let back = if app.active_tab.is_more_view() {
            " · Esc More"
        } else {
            ""
        };
        Line::from(format!("{local}{back} · Tab tabs · h help · q quit"))
    };

    if app.chrome.help.help_open {
        draw_help_tab(frame, app, chunks[2]);
    } else if app.active_tab == TabKind::More {
        draw_more_menu(frame, app, chunks[2]);
    } else if app.service.health_ok {
        let tab_ctx = TabRenderContext::new(app);
        match app.active_tab {
            TabKind::More => unreachable!("More is rendered independently of backend health"),
            TabKind::Jobs => super::tabs::jobs::draw(frame, app, chunks[2]),
            TabKind::Supervisor => super::tabs::supervisor::draw(frame, app, chunks[2]),
            TabKind::Offline => super::tabs::offline::draw(frame, app, chunks[2]),
            TabKind::Conversations => super::tabs::conversations::draw(frame, app, chunks[2]),
            TabKind::Resume => draw_resume_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Memories => draw_memories_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Agents => draw_agents_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Query => draw_query_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Activity => draw_activity_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Errors => draw_errors_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Project => draw_project_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Review => draw_review_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Watchers => draw_watchers_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Skills => draw_skills_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Automations => draw_automations_tab(frame, &tab_ctx, chunks[2]),
            TabKind::Embeddings => draw_embeddings_tab(frame, &tab_ctx, chunks[2]),
        }
    } else {
        draw_backend_recovery(frame, app, chunks[2]);
    }

    let footer_chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::from(companion.is_some())),
        Constraint::Length(u16::from(app.meta.profile == Profile::Dev)),
    ])
    .split(chunks[3]);
    frame.render_widget(
        Paragraph::new(control_line).style(Style::default().fg(Theme::MUTED).bg(Theme::PANEL_ALT)),
        footer_chunks[0],
    );
    frame.render_widget(
        Paragraph::new(app.chrome.status_message.as_str()).style(status_message_style(app)),
        footer_chunks[1],
    );
    draw_bottom_status_bar(frame, app, footer_chunks[2]);
    if let Some((version, freshness)) = companion {
        draw_companion_status_bar(frame, version.as_deref(), freshness, footer_chunks[3]);
    }
    if app.meta.profile == Profile::Dev {
        draw_dev_status_bar(frame, app, footer_chunks[4]);
    }
}

/// Group headings occupy rows but selection indexes only destinations.
fn draw_more_menu(frame: &mut ratatui::Frame<'_>, app: &App, area: ratatui::layout::Rect) {
    let mut lines = Vec::new();
    let mut group = "";
    let mut selected_row = 0;
    for (index, (_, heading, label, description)) in MORE_ENTRIES.iter().enumerate() {
        if *heading != group {
            group = heading;
            lines.push(Line::from(Span::styled(
                *heading,
                Style::default()
                    .fg(Theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        let selected = index == app.chrome.more_selected;
        if selected {
            selected_row = lines.len();
        }
        let style = if selected {
            Style::default()
                .fg(Theme::SELECTION_FG)
                .bg(Theme::SELECTION_BG)
        } else {
            Style::default().fg(Theme::TEXT)
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{} {label:<18}", if selected { "›" } else { " " }),
                style,
            ),
            Span::styled(
                format!(" {description}"),
                if selected {
                    style
                } else {
                    Style::default().fg(Theme::MUTED)
                },
            ),
        ]));
    }
    let block = themed_block("More");
    let visible = block.inner(area).height as usize;
    let scroll = selected_row.saturating_sub(visible.saturating_sub(1));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((scroll as u16, 0)),
        area,
    );
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn primary_tabs_fit_eighty_columns() {
        let width: usize = VISIBLE_TABS.iter().map(|tab| tab.label().len() + 3).sum();
        assert!(width <= 80);
        assert_eq!(
            VISIBLE_TABS.map(TabKind::label),
            [
                "Memories",
                "Activity",
                "Query",
                "Review",
                "Conversations",
                "More"
            ]
        );
    }

    #[test]
    fn more_has_only_flat_selectable_destinations() {
        assert_eq!(MORE_ENTRIES.len(), 11);
        assert_eq!(
            MORE_ENTRIES
                .iter()
                .filter(|entry| entry.1 == "Project work")
                .count(),
            3
        );
        for (tab, _, label, description) in MORE_ENTRIES {
            assert!(tab.is_more_view());
            assert!(!label.is_empty() && !description.is_empty());
            assert_eq!(tab.index(), TabKind::More.index());
        }
    }
}
