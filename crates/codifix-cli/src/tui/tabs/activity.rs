// SPDX-License-Identifier: AGPL-3.0-or-later

use super::super::app::*;
use super::super::theme::{Theme, themed_block};
use super::{TabAction, TabContext, TabRenderContext};
use crossterm::event::{Event, KeyCode};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Borders, Paragraph, Row, Table, Wrap},
};

pub(in crate::tui) fn draw_activity_tab(
    frame: &mut ratatui::Frame<'_>,
    ctx: &TabRenderContext<'_>,
    area: Rect,
) {
    let app = ctx.app;
    let mut briefing_lines = activity_briefing_lines(app);
    briefing_lines.extend(
        llm_audit_status_lines(app)
            .into_iter()
            .filter(|line| line.width() > 0),
    );
    let briefing = Paragraph::new(briefing_lines).wrap(Wrap { trim: false });
    let briefing_rows = briefing.line_count(area.width);
    let event_rows = app
        .activity
        .activity_events
        .len()
        .clamp(1, (area.height as usize / 3).max(1));
    let [log_area, detail_area, briefing_area] = Layout::vertical([
        Constraint::Length(event_rows as u16 + 2),
        Constraint::Min(3),
        Constraint::Length((briefing_rows + 1).min((area.height as usize / 3).max(2)) as u16),
    ])
    .areas(area);
    frame.render_widget(
        briefing.block(themed_block("Get up to speed").borders(Borders::TOP)),
        briefing_area,
    );

    let header = Row::new(["When", "Kind", "Tok", "Ms", "Summary"]).style(
        Style::default()
            .fg(Theme::ACCENT_STRONG)
            .bg(Theme::PANEL_ALT)
            .add_modifier(Modifier::BOLD),
    );
    let rows = app.activity.activity_events.iter().map(activity_row);
    let table = Table::new(
        rows,
        [
            Constraint::Length(23),
            Constraint::Length(11),
            Constraint::Length(7),
            Constraint::Length(6),
            Constraint::Fill(1),
        ],
    )
    .column_spacing(1)
    .header(header)
    .row_highlight_style(
        Style::default()
            .fg(Theme::SELECTION_FG)
            .bg(Theme::SELECTION_BG)
            .add_modifier(Modifier::BOLD),
    )
    .block(
        themed_block(format!(
            "Event log · {} events",
            app.activity.activity_events.len()
        ))
        .borders(Borders::TOP),
    );
    let mut state = app.activity.activity_table_state;
    frame.render_stateful_widget(table, log_area, &mut state);

    let mut detail_lines = if let Some(entry) = app
        .activity
        .activity_events
        .get(app.activity.activity_selected_index)
    {
        activity_detail_lines(entry)
    } else {
        vec![Line::from(Span::styled(
            "No activity yet. Keep the TUI open while queries, captures, curations, reindexing, re-embedding, archiving, or deletions happen for this project.",
            Style::default().fg(Theme::MUTED),
        ))]
    };

    if briefing_rows + 1 > briefing_area.height as usize {
        detail_lines.push(Line::from(section_span("Get up to speed")));
        detail_lines.extend(activity_briefing_lines(app));
        detail_lines.extend(llm_audit_status_lines(app));
    }
    let detail = Paragraph::new(detail_lines)
        .scroll((app.activity.activity_detail_scroll, 0))
        .style(Style::default().bg(Theme::PANEL))
        .wrap(Wrap { trim: false })
        .block(
            themed_block(format!(
                "Selected event · PgUp/PgDn read · {}",
                app.activity.activity_detail_scroll
            ))
            .borders(Borders::TOP),
        );
    frame.render_widget(detail, detail_area);
}

pub(in crate::tui) fn update(
    event: &Event,
    state: &mut ActivityTabState,
    _ctx: &mut TabContext,
) -> TabAction {
    match event {
        Event::Key(key) => match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                move_activity_selection(state, 1);
                TabAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                move_activity_selection(state, -1);
                TabAction::Redraw
            }
            KeyCode::PageDown => {
                state.activity_detail_scroll = state.activity_detail_scroll.saturating_add(8);
                TabAction::Redraw
            }
            KeyCode::PageUp => {
                state.activity_detail_scroll = state.activity_detail_scroll.saturating_sub(8);
                TabAction::Redraw
            }
            KeyCode::Home => {
                state.activity_detail_scroll = 0;
                TabAction::Redraw
            }
            _ => TabAction::None,
        },
        _ => TabAction::None,
    }
}

fn move_activity_selection(state: &mut ActivityTabState, delta: isize) {
    if state.activity_events.is_empty() {
        return;
    }
    let next = (state.activity_selected_index as isize + delta)
        .clamp(0, state.activity_events.len().saturating_sub(1) as isize) as usize;
    if next != state.activity_selected_index {
        state.activity_selected_index = next;
        state.activity_detail_scroll = 0;
        state
            .activity_table_state
            .select(Some(state.activity_selected_index));
    }
}
