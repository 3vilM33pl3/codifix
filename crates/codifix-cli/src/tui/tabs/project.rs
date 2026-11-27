// SPDX-License-Identifier: AGPL-3.0-or-later

use super::super::app::*;
use super::super::theme::{Theme, themed_block};
use super::{TabAction, TabContext, TabRenderContext};
use crate::commands::memory_ops::SourceKindString;
use crossterm::event::{Event, KeyCode};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

pub(in crate::tui) fn draw_project_tab(
    frame: &mut ratatui::Frame<'_>,
    ctx: &TabRenderContext<'_>,
    area: Rect,
) {
    let app = ctx.app;
    let mut lines = vec![
        metric_line(
            "Project",
            Span::styled(&app.meta.overview.project, Style::default().fg(Theme::TEXT)),
        ),
        metric_line(
            "Linear tracking (L)",
            Span::styled(
                &app.project_tab.linear_status,
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Latest plan",
            Span::styled(latest_plan_display(app), Style::default().fg(Theme::TEXT)),
        ),
        Line::from(vec![
            label_span("Service: "),
            service_span(&app.meta.overview.service_status),
            Span::raw("   "),
            label_span("Database: "),
            service_span(&app.meta.overview.database_status),
        ]),
        Line::from(vec![
            label_span("Memories: "),
            Span::styled(
                format!(
                    "{} total / {} active / {} archived",
                    app.meta.overview.memory_entries_total,
                    app.meta.overview.active_memories,
                    app.meta.overview.archived_memories
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ]),
        Line::from(vec![
            label_span("Confidence bins: "),
            Span::styled(
                format!(
                    "{} high / {} medium / {} low",
                    app.meta.overview.high_confidence_memories,
                    app.meta.overview.medium_confidence_memories,
                    app.meta.overview.low_confidence_memories
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ]),
        metric_line(
            "Recent 7d",
            Span::styled(
                format!(
                    "{} memories / {} captures",
                    app.meta.overview.recent_memories_7d, app.meta.overview.recent_captures_7d
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Raw captures",
            Span::styled(
                format!(
                    "{} total / {} uncurated",
                    app.meta.overview.raw_captures_total, app.meta.overview.uncurated_raw_captures
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Tasks / Sessions / Runs",
            Span::styled(
                format!(
                    "{} / {} / {}",
                    app.meta.overview.tasks_total,
                    app.meta.overview.sessions_total,
                    app.meta.overview.curation_runs_total
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Last memory / curation",
            Span::styled(
                format!(
                    "{} / {}",
                    format_timestamp(app.meta.overview.last_memory_at),
                    format_timestamp(app.meta.overview.last_curation_at)
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Last capture / oldest uncurated",
            Span::styled(
                format!(
                    "{} / {}",
                    format_timestamp(app.meta.overview.last_capture_at),
                    app.meta
                        .overview
                        .oldest_uncurated_capture_age_hours
                        .map(|hours| format!("{hours}h"))
                        .unwrap_or_else(|| "n/a".to_string())
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Tool versions",
            Span::styled(
                format!(
                    "memory {} / service {} / watcher {}",
                    app.meta.versions.mem_cli,
                    app.meta.versions.mem_service,
                    app.meta.versions.memory_watch
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Skill bundle",
            Span::styled(
                format!(
                    "v{} {} ({})",
                    app.meta.skill_inventory.bundle_version,
                    app.meta.skill_inventory.status.label(),
                    app.meta.skill_inventory.summary
                ),
                Style::default().fg(skill_bundle_status_color(app.meta.skill_inventory.status)),
            ),
        ),
        metric_line(
            "Automation",
            Span::styled(
                app.meta
                    .overview
                    .automation
                    .as_ref()
                    .map(format_automation_status)
                    .unwrap_or_else(|| "not configured".to_string()),
                Style::default().fg(Theme::TEXT),
            ),
        ),
        metric_line(
            "Watchers",
            Span::styled(watcher_summary_text(app), Style::default().fg(Theme::TEXT)),
        ),
        metric_line(
            "Curation policy",
            Span::styled(
                format!(
                    "{} / {} pending (see Review tab)",
                    app.review.replacement_policy, app.meta.overview.pending_replacement_proposals
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ),
    ];
    for (title, counts, empty) in [
        (
            "Memory types",
            app.meta
                .overview
                .memory_type_breakdown
                .iter()
                .map(|item| (item.memory_type.to_string(), item.count))
                .collect(),
            "No memory entries yet.",
        ),
        (
            "Source kinds",
            app.meta
                .overview
                .source_kind_breakdown
                .iter()
                .map(|item| {
                    (
                        item.source_kind.source_kind_string().to_string(),
                        item.count,
                    )
                })
                .collect(),
            "No sources yet.",
        ),
        (
            "Top tags",
            app.meta
                .overview
                .top_tags
                .iter()
                .map(|item| (item.name.clone(), item.count))
                .collect(),
            "No tags yet.",
        ),
        (
            "Top files",
            app.meta
                .overview
                .top_files
                .iter()
                .map(|item| (item.name.clone(), item.count))
                .collect(),
            "No file provenance yet.",
        ),
    ] {
        lines.push(Line::from(section_span(title)));
        lines.extend(lines_for_named_counts(counts, empty));
    }
    lines.push(Line::from(section_span("Recent activity")));
    lines.extend(recent_activity_lines(app));
    lines.push(Line::from(section_span("Operations")));
    lines.push(Line::from(
        "c curate · i reindex chunks · e materialize vectors · a archive low-value",
    ));
    lines.push(Line::from(
        "L Linear tracking · r refresh · Review: y approve / n reject / p policy",
    ));
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((app.project_tab.project_scroll, 0))
            .wrap(Wrap { trim: false })
            .style(Style::default().fg(Theme::TEXT).bg(Theme::PANEL))
            .block(themed_block("Project · j/k scroll · PgUp/PgDn page")),
        area,
    );
}

pub(in crate::tui) fn update(
    event: &Event,
    state: &mut ProjectTabState,
    _ctx: &mut TabContext,
) -> TabAction {
    match event {
        Event::Key(key) => match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                scroll_project(state, 1);
                TabAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                scroll_project(state, -1);
                TabAction::Redraw
            }
            KeyCode::PageDown => {
                scroll_project(state, 8);
                TabAction::Redraw
            }
            KeyCode::PageUp => {
                scroll_project(state, -8);
                TabAction::Redraw
            }
            KeyCode::Home => {
                state.project_scroll = 0;
                TabAction::Redraw
            }
            _ => TabAction::None,
        },
        _ => TabAction::None,
    }
}

fn scroll_project(state: &mut ProjectTabState, delta: i16) {
    state.project_scroll = if delta.is_negative() {
        state.project_scroll.saturating_sub(delta.unsigned_abs())
    } else {
        state
            .project_scroll
            .saturating_add(u16::try_from(delta).unwrap_or(0))
    };
}
