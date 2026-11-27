// SPDX-License-Identifier: AGPL-3.0-or-later

use super::super::app::*;
use super::super::theme::{Theme, section_bar};
use super::{TabAction, TabContext, TabRenderContext};
use crate::commands::api::ApiClient;
use codifix_record::MemoryEntryResponse;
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
    let key = app.review_target_key();
    let selected_detail = app.review.target.detail.as_ref().filter(|detail| {
        key.as_ref()
            .is_some_and(|key| review_target_matches(key, detail))
    });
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
    let mut evidence_text = format!(
        "Proposed {} · {} · score {} · policy {}\n{}",
        format_timestamp_medium(proposal.created_at),
        proposal.candidate_memory_type,
        proposal.score,
        proposal.policy,
        proposal.reasons.join(" · ")
    );
    if app.review.target.loading {
        evidence_text.push_str("\nLoading current target canonical text…");
    } else if let Some(error) = &app.review.target.error {
        evidence_text.push_str(&format!(
            "\nTarget canonical text unavailable: {error}. Showing fallback; r refresh retries."
        ));
    }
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

/// Proposal identity and the currently listed target version bind every load.
fn review_target_matches(key: &ReviewTargetKey, detail: &MemoryEntryResponse) -> bool {
    detail.id == key.memory_id
        && detail.project == key.project
        && !detail.is_tombstone
        && key
            .version_no
            .is_none_or(|version| detail.version_no == version)
}

impl App {
    pub(in crate::tui) fn review_target_key(&self) -> Option<ReviewTargetKey> {
        let proposal = self
            .review
            .replacement_proposals
            .get(self.review.replacement_selected_index)?;
        if proposal.project != self.project {
            return None;
        }
        Some(ReviewTargetKey {
            project: self.project.clone(),
            proposal_id: proposal.id,
            memory_id: proposal.target_memory_id,
            version_no: self
                .memories
                .all_memories
                .iter()
                .find(|item| item.id == proposal.target_memory_id && item.origin.is_none())
                .map(|item| item.version_no),
        })
    }

    pub(in crate::tui) fn invalidate_review_target(&mut self) {
        let generation = self.review.target.generation.wrapping_add(1);
        let refreshing = self.review.target.refreshing;
        self.review.target = ReviewTargetState {
            generation,
            refreshing,
            ..Default::default()
        };
    }

    pub(in crate::tui) fn request_review_target(&mut self, api: &ApiClient) {
        if self.active_tab != TabKind::Review || self.review.target.refreshing {
            return;
        }
        let key = self.review_target_key();
        if self.review.target.key == key {
            return;
        }
        self.invalidate_review_target();
        let Some(key) = key else {
            return;
        };
        self.review.target.key = Some(key.clone());
        // Reuse only a bound current detail, never an arbitrary selected memory.
        if let Some(detail) = self
            .memories
            .selected_detail
            .as_ref()
            .filter(|detail| review_target_matches(&key, detail))
        {
            self.review.target.detail = Some(detail.clone());
            self.chrome.needs_redraw = true;
            return;
        }
        self.review.target.loading = true;
        self.chrome.needs_redraw = true;
        let generation = self.review.target.generation;
        let api = api.clone();
        let tx = self.background_tx.clone();
        tokio::spawn(async move {
            let result = api
                .memory_detail(&key.memory_id.to_string())
                .await
                .map_err(|error| error.to_string());
            let _ = tx.send(BackgroundEvent::ReviewTargetLoaded {
                generation,
                key,
                result: Box::new(result),
            });
        });
    }

    pub(in crate::tui) fn apply_review_target(
        &mut self,
        generation: u64,
        key: ReviewTargetKey,
        result: Result<MemoryEntryResponse, String>,
    ) {
        if self.active_tab != TabKind::Review
            || self.review.target.refreshing
            || generation != self.review.target.generation
            || self.review.target.key.as_ref() != Some(&key)
            || self.review_target_key().as_ref() != Some(&key)
        {
            return;
        }
        self.review.target.loading = false;
        match result {
            Ok(detail) if review_target_matches(&key, &detail) => {
                self.review.target.detail = Some(detail);
                self.review.target.error = None;
            }
            Ok(_) => {
                self.review.target.detail = None;
                self.review.target.error =
                    Some("response did not match the selected project's target version".into());
            }
            Err(error) => {
                self.review.target.detail = None;
                self.review.target.error = Some(error);
            }
        }
        self.chrome.needs_redraw = true;
    }
}
