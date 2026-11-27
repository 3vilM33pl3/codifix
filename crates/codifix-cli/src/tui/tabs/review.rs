// SPDX-License-Identifier: AGPL-3.0-or-later

use super::super::app::*;
use super::super::theme::{Theme, section_bar};
use super::{TabAction, TabContext, TabRenderContext};
use crossterm::event::{Event, KeyCode};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Row, Table, Wrap},
};

pub(in crate::tui) fn draw_review_tab(
    frame: &mut ratatui::Frame<'_>,
    ctx: &TabRenderContext<'_>,
    area: Rect,
) {
    let app = ctx.app;
    let pending = app.review.replacement_proposals.len();
    let queue_rows = pending.clamp(1, (area.height as usize / 3).max(1));
    let [queue, comparison, evidence] = Layout::vertical([
        Constraint::Length(queue_rows as u16 + 2),
        Constraint::Fill(2),
        Constraint::Fill(1),
    ])
    .areas(area);
    let queue_title = format!(
        "Replacement queue · {pending} pending · policy {}",
        app.review.replacement_policy
    );
    let Some(proposal) = app
        .review
        .replacement_proposals
        .get(app.review.replacement_selected_index)
    else {
        frame.render_widget(
            Paragraph::new("No pending replacement proposals.")
                .block(section_bar(queue_title, false)),
            area,
        );
        return;
    };
    let rows = app
        .review
        .replacement_proposals
        .iter()
        .enumerate()
        .map(|(idx, proposal)| {
            Row::new(vec![
                Line::from((idx + 1).to_string()),
                Line::from(proposal.target_summary.as_str()),
                Line::from(Span::styled(
                    proposal.candidate_summary.as_str(),
                    Style::default().fg(Theme::ACCENT),
                )),
                Line::from(proposal.score.to_string()),
            ])
        });
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Fill(1),
            Constraint::Fill(1),
            Constraint::Length(6),
        ],
    )
    .header(
        Row::new(["#", "Target", "Candidate", "Score"]).style(
            Style::default()
                .fg(Theme::TITLE)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(Style::default().bg(Theme::SELECTION_BG))
    .block(section_bar(queue_title, false));
    let mut state = app.review.review_table_state;
    frame.render_stateful_widget(table, queue, &mut state);

    let [target, candidate] = if area.width >= 100 {
        Layout::horizontal([Constraint::Fill(1); 2]).areas(comparison)
    } else {
        Layout::vertical([Constraint::Fill(1); 2]).areas(comparison)
    };
    let selected_detail = app
        .memories
        .selected_detail
        .as_ref()
        .filter(|detail| detail.id == proposal.target_memory_id);
    let item = app
        .memories
        .all_memories
        .iter()
        .find(|item| item.id == proposal.target_memory_id);
    let (target_title, target_body) = if let Some(detail) = selected_detail {
        ("Current · target", detail.canonical_text.as_str())
    } else if let Some(item) = item.filter(|item| !item.preview.is_empty()) {
        ("Current · target preview", item.preview.as_str())
    } else {
        ("Current · target summary", proposal.target_summary.as_str())
    };
    let evidence_text = format!(
        "Proposed {} · {} · score {} · policy {}\n{}",
        format_timestamp_medium(proposal.created_at),
        proposal.candidate_memory_type,
        proposal.score,
        proposal.policy,
        proposal.reasons.join(" · ")
    );
    let mut max_offset = 0;
    for (area, title, text) in [
        (target, target_title, target_body),
        (
            candidate,
            "Candidate · proposed text",
            proposal.candidate_canonical_text.as_str(),
        ),
        (evidence, "Evidence · d/u scroll", evidence_text.as_str()),
    ] {
        let block = section_bar(title, false);
        let inner = block.inner(area);
        let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
        let limit = paragraph
            .line_count(inner.width)
            .saturating_sub(usize::from(inner.height))
            .min(u16::MAX as usize) as u16;
        max_offset = max_offset.max(limit);
        let offset = if app.review.scroll_proposal == Some(proposal.id) {
            app.review.detail_scroll.min(limit)
        } else {
            0
        };
        frame.render_widget(paragraph.scroll((offset, 0)).block(block), area);
    }
    app.review.scroll_limit.set(max_offset);
}

pub(in crate::tui) fn update(
    event: &Event,
    state: &mut ReviewTabState,
    _ctx: &mut TabContext,
) -> TabAction {
    match event {
        Event::Key(key) => match key.code {
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Char(']') => {
                select_replacement_proposal(state, 1);
                TabAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('[') => {
                select_replacement_proposal(state, -1);
                TabAction::Redraw
            }
            KeyCode::Char(ch @ ('d' | 'u')) if key.modifiers.is_empty() => {
                if let Some(proposal) = state
                    .replacement_proposals
                    .get(state.replacement_selected_index)
                {
                    let previous = if state.scroll_proposal == Some(proposal.id) {
                        state.detail_scroll.min(state.scroll_limit.get())
                    } else {
                        0
                    };
                    state.scroll_proposal = Some(proposal.id);
                    state.detail_scroll = if ch == 'd' {
                        previous.saturating_add(3).min(state.scroll_limit.get())
                    } else {
                        previous.saturating_sub(3)
                    };
                }
                TabAction::Redraw
            }
            KeyCode::PageDown => {
                select_replacement_proposal(state, 8);
                TabAction::Redraw
            }
            KeyCode::PageUp => {
                select_replacement_proposal(state, -8);
                TabAction::Redraw
            }
            KeyCode::Home => {
                jump_replacement_proposal(state, 0);
                TabAction::Redraw
            }
            KeyCode::End => {
                let len = state.replacement_proposals.len();
                jump_replacement_proposal(state, len.saturating_sub(1));
                TabAction::Redraw
            }
            _ => TabAction::None,
        },
        _ => TabAction::None,
    }
}

fn select_replacement_proposal(state: &mut ReviewTabState, delta: isize) {
    let len = state.replacement_proposals.len();
    if len == 0 {
        state.replacement_selected_index = 0;
        state.review_table_state.select(None);
        return;
    }
    let cur = state.replacement_selected_index as isize;
    let next = ((cur + delta) % len as isize + len as isize) % len as isize;
    state.replacement_selected_index = next as usize;
    state
        .review_table_state
        .select(Some(state.replacement_selected_index));
}

fn jump_replacement_proposal(state: &mut ReviewTabState, index: usize) {
    let len = state.replacement_proposals.len();
    if len == 0 {
        state.replacement_selected_index = 0;
        state.review_table_state.select(None);
        return;
    }
    state.replacement_selected_index = index.min(len - 1);
    state
        .review_table_state
        .select(Some(state.replacement_selected_index));
}
