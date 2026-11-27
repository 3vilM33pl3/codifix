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
    pub outgoing: Vec<Line<'static>>,
    pub incoming: Vec<Line<'static>>,
    pub notices: Vec<Line<'static>>,
}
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

impl Panes {
    fn exchange<'a>(
        &mut self,
        state: &ConversationsState,
        detail: &ExchangeDetail,
        events: impl IntoIterator<Item = &'a codifix_record::agency_observation::ExchangeEvent>,
    ) {
        let (initiator, responder) = participants(state, &detail.exchange);
        for event in events {
            let (kind, body) = transcript_event(detail, event);
            if !visible_event(kind, body) {
                continue;
            }
            if let Some(notice) = recorded_notice(kind, body) {
                self.notices.push(Line::from(format!(
                    "{} · {}",
                    event.recorded_at.to_rfc3339(),
                    notice
                )));
                continue;
            }
            if kind == "snapshot" {
                self.notices.extend(message_rows(
                    "Snapshot",
                    "speaker unknown".into(),
                    body,
                    Theme::MUTED,
                ));
                continue;
            }
            let request_side = matches!(kind, "request" | "answer");
            let incoming = if request_side {
                detail.exchange.direction == "incoming"
            } else {
                detail.exchange.direction != "incoming"
            };
            let speaker = if request_side { initiator } else { responder };
            let timestamp = if detail.exchange.journal_available {
                event
                    .recorded_at
                    .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                    .replace('T', " ")
            } else {
                "retained · time unknown".into()
            };
            let rows = message_rows(
                speaker,
                timestamp,
                body,
                if incoming { INCOMING } else { OUTGOING },
            );
            if incoming {
                self.incoming.extend(rows);
            } else {
                self.outgoing.extend(rows);
            }
        }
    }
    pub fn limit(&self, area: Rect) -> usize {
        let (notice, panes) = regions(area, self.notices.len());
        let notes_limit = Paragraph::new(self.notices.clone())
            .wrap(Wrap { trim: false })
            .line_count(notice.width)
            .saturating_sub(notice.height as usize);
        [&self.outgoing, &self.incoming]
            .into_iter()
            .zip(panes.iter())
            .map(|(rows, area)| {
                let inner = crate::tui::theme::themed_block("").inner(*area);
                Paragraph::new(rows.clone())
                    .wrap(Wrap { trim: false })
                    .line_count(inner.width)
                    .saturating_sub(inner.height as usize)
            })
            .max()
            .unwrap_or(0)
            .max(notes_limit)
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
    if live {
        if !state.live.loaded {
            panes.notices.push(line("Loading the conversation…"));
        }
        let mut events = state
            .live
            .visible()
            .flat_map(|detail| detail.events.iter().map(move |event| (detail, event)))
            .collect::<Vec<_>>();
        events.sort_by_key(|(detail, event)| {
            (event.recorded_at, event.sequence, detail.exchange.task_id)
        });
        for (detail, event) in events {
            panes.exchange(state, detail, std::iter::once(event));
        }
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
        panes.exchange(state, detail, &detail.events);
        if detail.events_truncated {
            panes.notices.push(line(
                "Service detail limit reached; some events are unavailable.",
            ));
        }
    }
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
            let (column, accent) = match role.as_str() {
                "human" => (&mut panes.outgoing, OUTGOING),
                "specialist" => (&mut panes.incoming, INCOMING),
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
        }
    }
    panes
}
fn regions(area: Rect, notices: usize) -> (Rect, std::rc::Rc<[Rect]>) {
    let chunks = Layout::vertical([
        Constraint::Length(if notices == 0 {
            0
        } else {
            2.min(area.height.saturating_sub(4))
        }),
        Constraint::Min(0),
    ])
    .split(area);
    (
        chunks[0],
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(chunks[1]),
    )
}
pub(super) fn draw(frame: &mut ratatui::Frame<'_>, panes: Panes, area: Rect, offset: usize) {
    let (notice, columns) = regions(area, panes.notices.len());
    // Context scroll shares the same offset as messages so disclosures and task cards remain reachable.
    let notes_limit = Paragraph::new(panes.notices.clone())
        .wrap(Wrap { trim: false })
        .line_count(notice.width)
        .saturating_sub(notice.height as usize);
    let (notes, note_offset) = live_window(panes.notices, notice.width, offset.min(notes_limit));
    frame.render_widget(
        Paragraph::new(notes)
            .style(Style::default().fg(Theme::MUTED))
            .wrap(Wrap { trim: false })
            .scroll((note_offset, 0)),
        notice,
    );
    for (rows, title, accent, column) in [
        (panes.outgoing, "Outgoing · from here", OUTGOING, columns[0]),
        (panes.incoming, "Incoming · to here", INCOMING, columns[1]),
    ] {
        let block = themed_block(title)
            .border_style(Style::default().fg(accent))
            .title_style(Style::default().fg(accent).add_modifier(Modifier::BOLD));
        let inner = block.inner(column);
        let rows = if rows.is_empty() {
            vec![Line::styled(
                "No messages",
                Style::default().fg(Theme::MUTED),
            )]
        } else {
            rows
        };
        let limit = Paragraph::new(rows.clone())
            .wrap(Wrap { trim: false })
            .line_count(inner.width)
            .saturating_sub(inner.height as usize);
        let (rows, offset) = live_window(rows, inner.width, offset.min(limit));
        frame.render_widget(
            Paragraph::new(rows)
                .wrap(Wrap { trim: false })
                .scroll((offset, 0))
                .block(block),
            column,
        );
    }
}
