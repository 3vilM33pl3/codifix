// SPDX-License-Identifier: AGPL-3.0-or-later

// SPDX-License-Identifier: AGPL-3.0-or-later

use codifix_record::WatcherHealth;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

#[allow(unused_imports)]
use super::*;
use crate::tui::{app::*, theme::Theme};

fn monitoring_label(watcher: &codifix_record::WatcherPresence) -> String {
    format!(
        "  Monitoring: {} — {}",
        watcher.agent_cli.as_deref().unwrap_or("Agent"),
        watcher
            .agent_session_kind
            .map(|kind| kind.label())
            .unwrap_or("Session type unknown")
    )
}

pub(in crate::tui) fn watcher_summary_text(app: &App) -> String {
    let Some(summary) = &app.meta.overview.watchers else {
        return "no watcher presence reported".to_string();
    };

    format!(
        "{} healthy / {} unhealthy / stale after {}s / last {}",
        summary.active_count,
        summary.unhealthy_count,
        summary.stale_after_seconds,
        summary
            .last_heartbeat_at
            .map(format_timestamp_short)
            .unwrap_or_else(|| "n/a".to_string())
    )
}

pub(in crate::tui) fn watcher_detail_lines(app: &App) -> Vec<Line<'static>> {
    let Some(summary) = &app.meta.overview.watchers else {
        return vec![
            Line::from(Span::styled(
                "No watcher presence reported.",
                Style::default().fg(Theme::MUTED),
            )),
            Line::from(Span::styled(
                "Start the manager with `codifix watcher manager enable`, or use `codifix watcher enable --project <slug>` / `codifix watcher run --project <slug>` for manual mode.",
                Style::default().fg(Theme::MUTED),
            )),
        ];
    };
    if summary.watchers.is_empty() {
        return vec![
            Line::from(Span::styled(
                format!(
                    "0 healthy watcher(s), {} unhealthy. Stale after {}s.",
                    summary.unhealthy_count, summary.stale_after_seconds
                ),
                Style::default().fg(Theme::MUTED),
            )),
            Line::from(Span::styled(
                "Start the manager with `codifix watcher manager enable`, or use `codifix watcher enable --project <slug>` / `codifix watcher run --project <slug>` for manual mode.",
                Style::default().fg(Theme::MUTED),
            )),
        ];
    }

    let mut lines = vec![Line::styled(
        "HOST             PID     MODE       HEALTH      HEARTBEAT",
        Style::default().fg(Theme::ACCENT),
    )];
    for watcher in &summary.watchers {
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "{:16.16} {:7} {:10.10} ",
                    watcher.hostname, watcher.pid, watcher.mode
                ),
                Style::default().fg(Theme::TEXT),
            ),
            Span::styled(
                format!("{:11}", watcher_health_label(&watcher.health)),
                watcher_health_span(&watcher.health).style,
            ),
            Span::styled(
                format_timestamp_medium(watcher.last_heartbeat_at),
                Style::default().fg(Theme::MUTED),
            ),
        ]));
    }
    lines.push(Line::from(section_span("Watcher details")));
    for watcher in &summary.watchers {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{} · ", watcher.hostname),
                Style::default().fg(Theme::ACCENT),
            ),
            watcher_health_span(&watcher.health),
            Span::styled(
                format!(
                    " · {} · {}",
                    if watcher.managed_by_service {
                        "managed"
                    } else {
                        "manual"
                    },
                    watcher.repo_root
                ),
                Style::default().fg(Theme::TEXT),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            format!(
                "Watcher {} · host service {}",
                watcher.watcher_id, watcher.host_service_id
            ),
            Style::default().fg(Theme::MUTED),
        )));
        if watcher.agent_cli.is_some() || watcher.agent_session_id.is_some() {
            lines.push(Line::styled(
                monitoring_label(watcher),
                Style::default().fg(Theme::ACCENT),
            ));
            lines.push(Line::styled(
                format!(
                    "Owner session {} · pid {}",
                    watcher.agent_session_id.as_deref().unwrap_or("n/a"),
                    watcher
                        .agent_pid
                        .map(|pid| pid.to_string())
                        .unwrap_or_else(|| "n/a".into())
                ),
                Style::default().fg(Theme::MUTED),
            ));
        }
        lines.push(Line::styled(
            format!(
                "Restart attempts {} · last {}",
                watcher.restart_attempt_count,
                watcher
                    .last_restart_attempt_at
                    .map(format_timestamp_full)
                    .unwrap_or_else(|| "never".into())
            ),
            Style::default().fg(Theme::MUTED),
        ));
    }
    lines.push(Line::styled("Manager: codifix watcher manager enable · manual: codifix watcher enable/run --project <slug>", Style::default().fg(Theme::MUTED)));

    lines
}

pub(in crate::tui) fn watcher_transition_status_message(
    summary: &str,
    health: &WatcherHealth,
    previous_health: Option<&WatcherHealth>,
    message: Option<&str>,
) -> String {
    if matches!(health, WatcherHealth::Healthy)
        && previous_health.is_some_and(|value| !matches!(value, WatcherHealth::Healthy))
    {
        format!("Watcher recovered: {summary}")
    } else if let Some(message) = message {
        format!("Watcher status: {summary} ({message})")
    } else {
        format!("Watcher status: {summary}")
    }
}

pub(in crate::tui) fn format_automation_status(
    status: &codifix_record::AutomationStatus,
) -> String {
    format!(
        "enabled={} mode={} dirty_files={} last_decision={}",
        status.enabled,
        match status.mode {
            codifix_record::AutomationMode::Suggest => "suggest",
            codifix_record::AutomationMode::Auto => "auto",
        },
        status.dirty_file_count.unwrap_or(0),
        status
            .last_decision
            .clone()
            .unwrap_or_else(|| "none".to_string())
    )
}

pub(in crate::tui) fn watcher_health_span(health: &WatcherHealth) -> Span<'static> {
    let (label, color) = match health {
        WatcherHealth::Healthy => ("healthy", Theme::SUCCESS),
        WatcherHealth::Stale => ("stale", Theme::WARNING),
        WatcherHealth::Restarting => ("restarting", Theme::ACCENT_STRONG),
        WatcherHealth::Failed => ("failed", Theme::DANGER),
    };
    Span::styled(
        label,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )
}

pub(in crate::tui) fn watcher_health_label(health: &WatcherHealth) -> &'static str {
    match health {
        WatcherHealth::Healthy => "healthy",
        WatcherHealth::Stale => "stale",
        WatcherHealth::Restarting => "restarting",
        WatcherHealth::Failed => "failed",
    }
}

pub(in crate::tui) fn watcher_bar_status_label(app: &App) -> &'static str {
    if !app.service.health_ok {
        return "unknown";
    }

    let Some(summary) = &app.meta.overview.watchers else {
        return "none";
    };

    if summary.unhealthy_count > 0 {
        "degraded"
    } else if summary.active_count > 0 {
        "ok"
    } else {
        "none"
    }
}

pub(in crate::tui) fn watcher_bar_status_color(app: &App) -> Color {
    match watcher_bar_status_label(app) {
        "ok" => Theme::SUCCESS,
        "none" => Theme::MUTED,
        "unknown" => Theme::WARNING,
        "degraded" => Theme::WARNING,
        _ => Theme::TEXT,
    }
}

pub(in crate::tui) fn watcher_bar_status_detail(app: &App) -> Option<String> {
    let summary = app.meta.overview.watchers.as_ref()?;
    if summary.unhealthy_count > 0 {
        Some(format!("{} unhealthy", summary.unhealthy_count))
    } else if summary.active_count > 0 {
        Some(format!("{} active", summary.active_count))
    } else {
        None
    }
}

#[cfg(test)]
mod session_label_tests {
    use super::*;

    #[test]
    fn watcher_monitoring_labels_are_explicit_and_legacy_is_unknown() {
        let mut watcher: codifix_record::WatcherPresence = serde_json::from_value(serde_json::json!({
            "watcher_id": "w", "project": "p", "repo_root": "/repo", "hostname": "host",
            "host_service_id": "service", "pid": 1, "mode": "suggest", "managed_by_service": true,
            "health": "healthy", "started_at": "2026-10-08T12:00:00Z",
            "last_heartbeat_at": "2026-10-08T12:00:00Z", "agent_cli": "codex"
        }))
        .unwrap();
        assert!(monitoring_label(&watcher).contains("Session type unknown"));
        watcher.agent_session_kind = Some(codifix_record::WatcherSessionKind::Desktop);
        assert!(monitoring_label(&watcher).contains("codex — Desktop session"));
        watcher.agent_session_kind = Some(codifix_record::WatcherSessionKind::Cli);
        assert!(monitoring_label(&watcher).contains("codex — CLI session"));
    }
}
