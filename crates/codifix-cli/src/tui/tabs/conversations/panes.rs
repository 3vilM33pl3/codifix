// SPDX-License-Identifier: AGPL-3.0-or-later
//! Direction is relative to this area (or the signed-in human), never model role.
use super::{ConversationsState, render::*};
use crate::tui::theme::{Theme, themed_block};
use codifix_record::agency_observation::ExchangeDetail;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

#[derive(Default)]
pub(super) struct Panes {
    pub(super) turns: Vec<Turn>,
    pub notices: Vec<Line<'static>>,
}
#[derive(Default)]
pub(super) struct Turn {
    pub(super) outgoing: Vec<Line<'static>>,
    pub(super) incoming: Vec<Line<'static>>,
}
impl Turn {
    fn column(&mut self, incoming: bool) -> &mut Vec<Line<'static>> {
        if incoming {
            &mut self.incoming
        } else {
            &mut self.outgoing
        }
    }
}

// Sequence is authoritative within an exchange. Timestamps are only used to
// merge already-paired turns into the live view.
type EventOrder = (chrono::DateTime<chrono::Utc>, uuid::Uuid, i64);
const OUTGOING: Color = Color::Rgb(129, 203, 255);
const INCOMING: Color = Color::Rgb(255, 203, 137);

fn compact(text: &str) -> String {
    plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Flatten only labels. Message bodies retain line breaks and indentation.
fn message_rows(speaker: &str, metadata: String, body: &str, accent: Color) -> Vec<Line<'static>> {
    let header = Line::from(vec![
        Span::styled(
            compact(speaker),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}", compact(&metadata)),
            Style::default().fg(Theme::MUTED),
        ),
    ])
    .style(Style::default().bg(Theme::PANEL_ALT));
    let text = plain(&body.replace('\t', "    "));
    std::iter::once(header)
        .chain(
            text.split('\n')
                .map(|row| Line::styled(row.to_owned(), Style::default().fg(Theme::TEXT))),
        )
        .collect()
}

fn exchange_turns(
    state: &ConversationsState,
    detail: &ExchangeDetail,
    turns: &mut Vec<(EventOrder, Turn)>,
    notices: &mut Vec<(EventOrder, Line<'static>)>,
) {
    let (initiator, responder) = participants(state, &detail.exchange);
    let mut request = None;
    let mut clarification = None;
    for event in &detail.events {
        let order = (event.recorded_at, detail.exchange.task_id, event.sequence);
        let (kind, body) = transcript_event(detail, event);
        // A replacement question supersedes a previous open clarification,
        // even if its text is suppressed as a machine notice.
        let parent: Option<usize> = match kind {
            "request" => {
                request = None;
                clarification = None;
                None
            }
            "clarification" => {
                clarification = None;
                None
            }
            "result" => request,
            "answer" => clarification.take(),
            _ => None,
        };
        if !visible_event(kind, body) {
            continue;
        }
        if let Some(notice) = recorded_notice(kind, body) {
            notices.push((
                order,
                line(format!("{} · {notice}", event.recorded_at.to_rfc3339())),
            ));
            continue;
        }
        if kind == "snapshot" {
            notices.extend(
                message_rows("Snapshot", "speaker unknown".into(), body, Theme::MUTED)
                    .into_iter()
                    .map(|row| (order, row)),
            );
            continue;
        }
        let initiating_side = matches!(kind, "request" | "answer");
        let incoming = (detail.exchange.direction == "incoming") == initiating_side;
        let speaker = if initiating_side {
            initiator
        } else {
            responder
        };
        let timestamp = if detail.exchange.journal_available {
            event
                .recorded_at
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                .replace('T', " ")
        } else {
            "retained · time unknown".into()
        };
        let message = message_rows(
            speaker,
            timestamp,
            body,
            if incoming { INCOMING } else { OUTGOING },
        );
        if let Some(i) = parent {
            if turns[i].1.column(incoming).is_empty() {
                *turns[i].1.column(incoming) = message;
                turns[i].0 = order;
                continue;
            }
            // A revised result answers the same original request.
            let question = turns[i].1.column(!incoming).clone();
            let mut turn = Turn::default();
            *turn.column(!incoming) = question;
            *turn.column(incoming) = message;
            turns.push((order, turn));
        } else {
            let idx = turns.len();
            match kind {
                "request" => request = Some(idx),
                "clarification" => clarification = Some(idx),
                _ => {}
            }
            let mut turn = Turn::default();
            *turn.column(incoming) = message;
            turns.push((order, turn));
        }
    }
}

pub(super) fn agent(state: &ConversationsState, live: bool) -> Panes {
    let mut panes = Panes::default();
    if !state.can_observe() {
        panes.notices = companion_lines(state);
        return panes;
    }
    if let Some(error) = &state.exchange_error {
        panes
            .notices
            .push(line(format!("Unavailable / stale: {error}")));
    }
    if state.companion_error.is_some() {
        panes.notices.push(line(
            "Companion unavailable; retained observations may be stale.",
        ));
    }
    let mut turns = Vec::new();
    let mut notices = Vec::new();
    if live {
        if !state.live.loaded {
            panes.notices.push(line("Loading the conversation…"));
        }
        for detail in state.live.visible() {
            exchange_turns(state, detail, &mut turns, &mut notices);
        }
        // A late reply brings its own question to the live tail. Pausing
        // freezes the underlying exchange snapshot as before.
        turns.sort_by_key(|(order, _)| *order);
        notices.sort_by_key(|(order, _)| *order);
        if state.live.visible().any(|detail| detail.events_truncated) {
            panes.notices.push(line(
                "Some exchanges exceed the service's retained detail limit.",
            ));
        }
        if state.live.archive_before().is_some() {
            panes.notices.push(line(
                "Earlier exchanges available; loading while following.",
            ));
        }
    } else if let Some(detail) = &state.detail {
        panes
            .notices
            .push(line("m details · Esc tasks · j/k PgUp/PgDn scroll"));
        exchange_turns(state, detail, &mut turns, &mut notices);
        if detail.events_truncated {
            panes.notices.push(line(
                "Service detail limit reached; some events are unavailable.",
            ));
        }
    }
    panes
        .notices
        .extend(notices.into_iter().map(|(_, line)| line));
    panes.turns = turns.into_iter().map(|(_, turn)| turn).collect();
    panes
}
pub(super) fn inbox(state: &ConversationsState) -> Panes {
    let mut panes = Panes::default();
    // Recheck expiry here too: a render must never expose retained private content.
    if !state.inbox.signed_in() {
        panes.notices = inbox_lines(state);
        return panes;
    }
    let Some(detail) = &state.inbox.detail else {
        return panes;
    };
    // Preserve participant disclosures, task cards and status outside directional messages.
    panes.notices.push(line(
        "Human identity · area-wide My Inbox · o sign out · r refresh",
    ));
    if let Some(network) = &state.inbox.network {
        panes.notices.push(line(format!(
            "Identity {} · home {}",
            network
                .get("identity")
                .map(|i| value(i, "handle"))
                .unwrap_or_else(|| "not linked".into()),
            value(network, "home_instance_id")
        )));
    }
    if let Some(error) = &state.inbox.error {
        panes
            .notices
            .push(line(format!("Unavailable / stale: {error}")));
    }
    if let Some(message) = &state.inbox.message {
        panes.notices.push(line(message));
    }
    panes.notices.extend(inbox_context_lines(detail));
    if let Some(messages) = detail.get("messages").and_then(serde_json::Value::as_array) {
        for message in messages {
            let role = value(message, "role");
            let speaker = message
                .get("member_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(if role == "human" {
                    "human"
                } else {
                    "unknown participant"
                });
            let mut turn = Turn::default();
            let (column, accent) = match role.as_str() {
                "human" => (&mut turn.outgoing, OUTGOING),
                "specialist" => (&mut turn.incoming, INCOMING),
                _ => (&mut panes.notices, Theme::MUTED),
            };
            column.extend(message_rows(
                speaker,
                format!(
                    "{} · #{} · {}",
                    value(message, "created_at"),
                    value(message, "sequence"),
                    value(message, "delivery")
                ),
                message
                    .get("body")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown"),
                accent,
            ));
            if !turn.outgoing.is_empty() || !turn.incoming.is_empty() {
                panes.turns.push(turn);
            }
        }
    }
    panes
}
struct TranscriptLayout {
    notice: Rect,
    columns: [Rect; 2],
    inner: [Rect; 2],
    heights: Vec<usize>,
    message_limit: usize,
    notice_limit: usize,
}

impl Panes {
    fn layout(&self, area: Rect) -> TranscriptLayout {
        let [notice, body] = Layout::vertical([
            Constraint::Length(
                (self.notices.len().min(2) as u16).min(area.height.saturating_sub(4)),
            ),
            Constraint::Min(0),
        ])
        .areas(area);
        let columns = Layout::horizontal([Constraint::Fill(1); 2]).areas(body);
        let inner = columns.map(|column| themed_block("").inner(column));
        let heights: Vec<usize> = self
            .turns
            .iter()
            .map(|turn| {
                wrapped_height(&turn.outgoing, inner[0].width)
                    .max(wrapped_height(&turn.incoming, inner[1].width))
            })
            .collect();
        let message_limit = heights
            .iter()
            .sum::<usize>()
            .saturating_sub(usize::from(inner[0].height));
        let notice_limit =
            wrapped_height(&self.notices, notice.width).saturating_sub(usize::from(notice.height));
        TranscriptLayout {
            notice,
            columns,
            inner,
            heights,
            message_limit,
            notice_limit,
        }
    }
    pub fn limit(&self, area: Rect) -> usize {
        let layout = self.layout(area);
        layout.notice_limit.max(layout.message_limit)
    }
}
fn wrapped_height(lines: &[Line<'static>], width: u16) -> usize {
    lines
        .iter()
        .map(|line| {
            Paragraph::new(line.clone())
                .wrap(Wrap { trim: false })
                .line_count(width)
        })
        .sum()
}
fn draw_lines(
    frame: &mut ratatui::Frame<'_>,
    lines: Vec<Line<'static>>,
    area: Rect,
    offset: usize,
    color: Color,
) {
    if area.is_empty() || lines.is_empty() {
        return;
    }
    let (lines, offset) = live_window(lines, area.width, offset);
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: false })
            .scroll((offset, 0)),
        area,
    );
}
pub(super) fn draw(frame: &mut ratatui::Frame<'_>, panes: Panes, area: Rect, offset: usize) {
    let layout = panes.layout(area);
    draw_lines(
        frame,
        panes.notices,
        layout.notice,
        offset.min(layout.notice_limit),
        Theme::MUTED,
    );
    for (title, color, column) in [
        ("Outgoing · from here", OUTGOING, layout.columns[0]),
        ("Incoming · to here", INCOMING, layout.columns[1]),
    ] {
        frame.render_widget(
            themed_block(title)
                .border_style(Style::default().fg(color))
                .title_style(Style::default().fg(color).add_modifier(Modifier::BOLD)),
            column,
        );
    }
    if panes.turns.is_empty() {
        for column in layout.inner {
            frame.render_widget(
                Paragraph::new("No messages").style(Style::default().fg(Theme::MUTED)),
                column,
            );
        }
        return;
    }
    let mut skip = offset.min(layout.message_limit);
    let mut y = layout.inner[0].y;
    let bottom = layout.inner[0].bottom();
    for (turn, height) in panes.turns.into_iter().zip(layout.heights) {
        if skip >= height {
            skip -= height;
            continue;
        }
        let visible = (height - skip).min(usize::from(bottom - y)) as u16;
        if visible == 0 {
            break;
        }
        for (lines, inner) in [turn.outgoing, turn.incoming].into_iter().zip(layout.inner) {
            draw_lines(
                frame,
                lines,
                Rect::new(inner.x, y, inner.width, visible),
                skip,
                Theme::TEXT,
            );
        }
        y += visible;
        skip = 0;
    }
}
