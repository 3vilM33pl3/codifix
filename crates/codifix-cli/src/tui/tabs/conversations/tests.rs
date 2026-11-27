// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;

fn scope(project: &str) -> ObservationScope {
    ObservationScope {
        endpoint: "https://local.test".into(),
        native_origin: Some("https://local.test".into()),
        area: Some(("workshop".into(), Uuid::from_u128(1))),
        project: project.into(),
    }
}
fn status() -> CompanionStatus {
    CompanionStatus {
        enabled: true,
        area: Some("workshop".into()),
        instance_id: Some(Uuid::from_u128(1)),
        state: "fresh".into(),
        last_heartbeat_at: None,
        version: Some("test".into()),
        exchange_access: true,
        enabled_specialists: vec!["inspector".into()],
        enrolled_peers: vec![],
        last_exchange_at: None,
    }
}
fn state() -> ConversationsState {
    ConversationsState {
        scope: Some(scope("p")),
        companion: Some(status()),
        ..Default::default()
    }
}
fn detail() -> ExchangeDetail {
    serde_json::from_value(json!({"exchange":{"task_id":Uuid::from_u128(7),"peer":"peer\u{1b}[31m","direction":"outgoing","specialist_id":"inspector","objective":"untrusted\u{202e} objective","status":"completed","created_at":"2026-11-18T12:00:00Z","updated_at":"2026-11-18T12:01:00Z","journal_available":false},"events":[{"sequence":1,"kind":"snapshot","body":"body\u{1b}]8;;https://evil.test\u{7}link","recorded_at":"2026-11-18T12:01:00Z"}],"events_truncated":false,"independently_verified":false,"remote_task_id":null})).unwrap()
}
#[test]
fn observation_replies_require_scope_and_channel_generation() {
    let mut s = state();
    s.companion_generation = 4;
    s.exchange_generation = 8;
    s.receive_observation(
        scope("other-project"),
        4,
        Ok(ObservationResult::Companion(status())),
    );
    assert_eq!(s.companion_generation, 4);
    s.companion = None;
    s.receive_observation(scope("p"), 3, Ok(ObservationResult::Companion(status())));
    assert!(s.companion.is_none());
    s.receive_observation(scope("p"), 4, Ok(ObservationResult::Companion(status())));
    assert!(s.companion.is_some());
    s.receive_observation(scope("p"), 7, Ok(ObservationResult::Detail(detail())));
    assert!(s.detail.is_none());
    s.receive_observation(scope("p"), 8, Ok(ObservationResult::Detail(detail())));
    assert!(s.detail.is_some());
    s.exchange_invalidate();
    s.receive_observation(scope("p"), 8, Ok(ObservationResult::Detail(detail())));
    assert!(s.detail.is_none());
}
#[test]
fn status_identity_mismatch_cannot_become_fresh() {
    let mut s = state();
    let mut wrong = status();
    wrong.instance_id = Some(Uuid::from_u128(2));
    s.receive_observation(scope("p"), 0, Ok(ObservationResult::Companion(wrong)));
    assert!(s.companion.is_none());
    assert!(
        s.companion_error
            .as_deref()
            .unwrap()
            .contains("does not match")
    );
}
#[test]
fn exchange_detail_renders_observed_limits_and_escapes_controls() {
    let mut s = state();
    s.exchange_metadata = true;
    s.detail = Some(detail());
    let text = render::exchange_lines(&s)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("independently verified: false"));
    assert!(text.contains("legacy task snapshot"));
    assert!(!text.contains('\u{1b}'));
    assert!(!text.contains('\u{7}'));
    assert!(!text.contains('\u{202e}'));
    assert!(text.contains("body�]8"));
}
#[test]
fn transcript_keeps_message_order_and_uses_the_actual_initiating_side() {
    use ratatui::layout::Alignment;

    let mut s = state();
    let mut d = detail();
    d.exchange.peer = "homelab".into();
    d.exchange.journal_available = true;
    d.events = [
        ("request", "Renew the certificates"),
        ("status", "working"),
        ("clarification", "Which namespace?"),
        ("answer", "Staging.\nUse the regular rollout."),
        ("result", "Job done"),
        ("status", "completed"),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(sequence, (kind, body))| codifix_record::agency_observation::ExchangeEvent {
            sequence: sequence as i64,
            kind: kind.into(),
            body: body.into(),
            recorded_at: d.exchange.updated_at,
        },
    )
    .collect();
    s.detail = Some(d.clone());
    let lines = render::exchange_lines(&s);
    assert_eq!(lines[1].to_string(), "workshop > Renew the certificates");
    assert_eq!(lines[2].to_string(), "Which namespace? < homelab");
    assert_eq!(lines[2].alignment, Some(Alignment::Right));
    assert_eq!(lines[3].to_string(), "workshop > Staging.");
    assert_eq!(lines[4].to_string(), "Use the regular rollout.");
    assert_eq!(lines[5].to_string(), "Job done < homelab");
    assert_eq!(lines.len(), 6);

    d.exchange.direction = "incoming".into();
    s.detail = Some(d);
    let lines = render::exchange_lines(&s);
    assert_eq!(lines[1].to_string(), "Renew the certificates < homelab");
    assert_eq!(lines[2].to_string(), "workshop > Which namespace?");
    assert_eq!(lines[5].to_string(), "workshop > Job done");
}

#[test]
fn transcript_labels_retained_snapshots_and_keeps_machine_receipts_neutral() {
    let mut s = state();
    let mut d = detail();
    d.exchange.peer = "homelab".into();
    let mut result = d.events[0].clone();
    d.events[0].body = "request: Check the \u{1b}service".into();
    result.body = "result: Verified delegated_result_reported".into();
    d.events.push(result);
    s.detail = Some(d);
    let lines = render::exchange_lines(&s);
    assert_eq!(
        lines[1].to_string(),
        "Earlier exchange · retained messages only"
    );
    assert_eq!(lines[2].to_string(), "workshop > Check the �service");
    assert_eq!(lines[3].to_string(), "Peer reported completion.");
}

#[test]
fn narrow_transcript_can_scroll_to_the_final_reply() {
    use ratatui::widgets::{Paragraph, Wrap};

    let mut s = state();
    let mut d = detail();
    d.exchange.peer = "lab".into();
    d.exchange.journal_available = true;
    d.events[0].kind = "request".into();
    d.events[0].body = "abcdef abcdef abcdef\n".repeat(12);
    let mut result = d.events[0].clone();
    result.kind = "result".into();
    result.body = "Done".into();
    d.events.push(result);
    s.detail = Some(d);
    let mut terminal = Terminal::new(TestBackend::new(11, 4)).unwrap();
    let paragraph = Paragraph::new(render::exchange_lines(&s)).wrap(Wrap { trim: false });
    terminal
        .draw(|f| {
            let end = render::scroll_limit(&paragraph, f.area());
            f.render_widget(paragraph.scroll((end, 0)), f.area());
        })
        .unwrap();
    let rendered: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(rendered.contains("Done < lab"));
}

fn live_item(id: u128, direction: &str, events: &[(i64, &str, &str)]) -> ExchangeDetail {
    let mut d = detail();
    d.exchange.task_id = Uuid::from_u128(id);
    d.exchange.peer = "homelab".into();
    d.exchange.direction = direction.into();
    d.exchange.journal_available = true;
    d.events = events
        .iter()
        .map(
            |(at, kind, body)| codifix_record::agency_observation::ExchangeEvent {
                sequence: *at,
                kind: (*kind).into(),
                body: (*body).into(),
                recorded_at: chrono::DateTime::from_timestamp(*at, 0).unwrap(),
            },
        )
        .collect();
    d
}

fn batch(details: Vec<ExchangeDetail>, next_before: Option<&str>) -> TranscriptBatch {
    TranscriptBatch {
        page: ExchangePage {
            exchanges: details
                .iter()
                .map(|detail| detail.exchange.clone())
                .collect(),
            next_before: next_before.map(str::to_owned),
        },
        details,
    }
}

fn transcript(s: &ConversationsState) -> String {
    render::live_lines(s)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn live_view_interleaves_directions_and_freezes_scrolled_history_until_resume() {
    let mut s = state();
    let request = live_item(
        1,
        "outgoing",
        &[
            (1, "request", "Check the certificates"),
            (3, "answer", "Staging"),
        ],
    );
    let response = live_item(2, "incoming", &[(2, "request", "Which environment?")]);
    s.live
        .accept(batch(vec![response.clone(), request.clone()], None), None);
    let first = transcript(&s);
    let a = first.find("workshop > Check the certificates").unwrap();
    let b = first.find("Which environment? < homelab").unwrap();
    let c = first.find("workshop > Staging").unwrap();
    assert!(a < b && b < c);

    s.live.pause(12);
    let mut complete = request;
    complete.events.push(
        live_item(1, "outgoing", &[(4, "result", "Job done")])
            .events
            .remove(0),
    );
    s.live
        .accept(batch(vec![complete.clone(), response.clone()], None), None);
    assert_eq!(transcript(&s), first);
    assert_eq!(s.live.scroll, 12);
    s.live.resume();
    assert!(transcript(&s).contains("Job done < homelab"));
    s.live.accept(batch(vec![complete, response], None), None);
    assert_eq!(transcript(&s).matches("Job done").count(), 1);
}

#[test]
fn live_window_reaches_the_tail_past_ratatuis_scroll_range() {
    use ratatui::text::Line;
    let mut lines = vec![Line::from("earlier"); usize::from(u16::MAX) + 5];
    lines.push(Line::from("Latest reply"));
    let offset = lines.len() - 1;
    let (window, offset) = render::live_window(lines, 20, offset);
    assert_eq!(window[usize::from(offset)].to_string(), "Latest reply");
}

#[test]
fn live_view_includes_older_pages_and_clears_history_on_access_loss() {
    let mut s = state();
    let newest = live_item(2, "outgoing", &[(2, "request", "New request")]);
    let older = live_item(1, "incoming", &[(1, "request", "Earlier reply")]);
    s.live
        .accept(batch(vec![newest.clone()], Some("older-page")), None);
    assert_eq!(s.live.archive_before(), Some("older-page"));
    s.live.accept(
        batch(vec![newest], Some("older-page")),
        Some(batch(vec![older], None)),
    );
    let text = transcript(&s);
    assert!(text.find("Earlier reply").unwrap() < text.find("New request").unwrap());
    s.live.pause(4);
    s.receive_observation(scope("p"), 0, Err("Observation returned HTTP 403".into()));
    assert!(!transcript(&s).contains("Earlier reply"));
    assert!(s.live.visible().next().is_none());
    assert!(!s.live.paused());
}

#[test]
fn human_replies_from_previous_scope_or_generation_are_discarded() {
    let mut s = state();
    s.receive_inbox(
        scope("old"),
        0,
        Ok(InboxResult::Page(json!([{"title":"private"}]))),
    );
    assert!(s.inbox.page.is_none());
    s.receive_inbox(
        scope("p"),
        99,
        Ok(InboxResult::Page(json!([{"title":"private"}]))),
    );
    assert!(s.inbox.page.is_none());
}
#[test]
fn signed_out_inbox_never_renders_retained_private_values() {
    let mut s = state();
    s.inbox.page = Some(json!([{"title":"private sentinel"}]));
    let text = render::inbox_lines(&s)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Signed out"));
    assert!(!text.contains("private sentinel"));
    s.inbox.check_expiry();
    assert!(s.inbox.page.is_none());
}
#[test]
fn plain_text_replaces_terminal_and_bidi_controls_but_keeps_lines() {
    assert_eq!(render::plain("a\n\t\u{1b}\u{7}\u{202e}b"), "a\n����b");
}
#[test]
fn exchange_renderer_is_safe_in_tiny_and_standard_viewports() {
    // Test the actual bounded Paragraph layout independently of live networking.
    let mut s = state();
    s.detail = Some(detail());
    let lines = render::exchange_lines(&s);
    for (width, height) in [(1, 1), (30, 8), (80, 24)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|f| {
                f.render_widget(
                    ratatui::widgets::Paragraph::new(lines.clone())
                        .wrap(ratatui::widgets::Wrap { trim: false }),
                    f.area(),
                )
            })
            .unwrap();
    }
}

#[test]
fn revoked_exchange_access_purges_and_fences_private_observations() {
    for failure in [
        "Observation returned HTTP 401",
        "Observation returned HTTP 403",
        "Observation returned HTTP 404",
    ] {
        let mut s = state();
        s.detail = Some(detail());
        s.peer = Some("private-peer".into());
        s.peer_draft = "private-peer".into();
        s.page = Some(ExchangePage {
            exchanges: vec![detail().exchange],
            next_before: None,
        });
        s.receive_observation(scope("p"), 0, Err(failure.into()));
        assert!(s.page.is_none());
        assert!(s.detail.is_none());
        assert!(s.peers().is_empty());
        assert!(s.peer.is_none());
        assert!(s.peer_draft.is_empty());
        s.receive_observation(scope("p"), 0, Ok(ObservationResult::Detail(detail())));
        assert!(s.detail.is_none());
        let text = render::exchange_lines(&s)
            .iter()
            .map(ToString::to_string)
            .collect::<String>();
        assert!(!text.contains("untrusted"));
    }
    let mut s = state();
    s.detail = Some(detail());
    let mut revoked = status();
    revoked.exchange_access = false;
    s.receive_observation(scope("p"), 0, Ok(ObservationResult::Companion(revoked)));
    assert!(s.detail.is_none());
    assert!(!s.can_observe());
    s.receive_observation(scope("p"), 0, Ok(ObservationResult::Detail(detail())));
    assert!(s.detail.is_none());
}
#[test]
fn identity_mismatch_clears_previously_visible_exchange_bodies() {
    let mut s = state();
    s.detail = Some(detail());
    let mut wrong = status();
    wrong.instance_id = Some(Uuid::from_u128(42));
    s.receive_observation(scope("p"), 0, Ok(ObservationResult::Companion(wrong)));
    assert!(s.detail.is_none());
    assert!(s.page.is_none());
    assert!(!s.can_observe());
}
#[test]
fn inbox_access_withdrawal_discards_rendered_private_cache() {
    for status in [401, 403, 404] {
        let mut s = state();
        s.inbox.page = Some(json!([{"title":"private sentinel"}]));
        s.receive_inbox(scope("p"), 0, Err(format!("Inbox returned HTTP {status}")));
        assert!(s.inbox.page.is_none());
        assert!(s.inbox.detail.is_none());
        s.receive_inbox(
            scope("p"),
            0,
            Ok(InboxResult::Page(json!([{"title":"stale private"}]))),
        );
        assert!(s.inbox.page.is_none());
    }
}

#[test]
fn human_detail_shows_participants_disclosures_messages_and_task_cards_as_plain_text() {
    let detail = json!({
        "conversation":{"id":"conversation","title":"Human conversation","paused":false},
        "members":[{"id":"member", "active":true, "specialist":{"display_name":"Inspector", "instance_id":"instance"}, "disclosure_summary":"Reviewed history only"}],
        "messages":[{"sequence":1,"role":"human","created_at":"today","delivery":"delivered","body":"hello\u{1b}[31m\u{202e}"}],
        "tasks":[{"id":"task", "status":"awaiting_human", "objective":"Inspect safely", "question":"Which scope?", "result":{"answer":"observed"}, "artifacts":[]}]
    });
    let text = render::inbox_detail_lines(&detail)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "Inspector",
        "Reviewed history only",
        "#1 human",
        "hello�[31m�",
        "awaiting_human",
        "Which scope?",
        "observed",
    ] {
        assert!(text.contains(expected), "missing {expected}");
    }
    assert!(!text.contains('\u{1b}'));
    assert!(!text.contains('\u{202e}'));
}

#[tokio::test]
async fn repeated_detail_scrolling_stops_at_the_end_and_can_move_back() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = App::new(
        "p".into(),
        "/tmp/test".into(),
        crate::tui::state::ToolVersions {
            mem_cli: "test".into(),
            mem_service: "test".into(),
            watch_manager: "test".into(),
            memory_watch: "test".into(),
        },
        false,
        codifix_config::Profile::Prod,
        tx,
    );
    let api = ApiClient::new(reqwest::Client::new(), serde_json::from_value(json!({"service":{"bind_addr":"127.0.0.1:1"},"database":{"url":"postgresql://unused/unused"}})).unwrap());
    app.observation_tick(&api);
    app.active_tab = TabKind::Conversations;
    app.conversations.tasks_view = true;
    app.conversations.companion = Some(status());
    app.conversations.companion_checked = Some(Instant::now());
    app.conversations.page = Some(ExchangePage {
        exchanges: vec![],
        next_before: None,
    });
    let mut d = detail();
    d.events[0].body = (0..150).map(|i| format!("line {i}\n")).collect();
    app.conversations.detail = Some(d);
    for _ in 0..100 {
        app.conversations_key(KeyEvent::from(KeyCode::PageDown), &api);
    }
    let end = app.conversations.scroll;
    assert!(end > 0 && end < 200);
    app.conversations_key(KeyEvent::from(KeyCode::PageUp), &api);
    assert_eq!(app.conversations.scroll, end.saturating_sub(8));
    assert!(app.conversations_key(KeyEvent::from(KeyCode::Char('m')), &api));
    assert!(app.conversations.exchange_metadata);
    assert_eq!(app.conversations.scroll, 0);
    app.conversations_key(KeyEvent::from(KeyCode::Char('m')), &api);
    assert!(!app.conversations.exchange_metadata);
}

#[test]
fn missing_companion_route_clears_cached_heartbeat_and_exchange_detail() {
    let mut s = state();
    s.detail = Some(detail());
    s.receive_observation(
        scope("p"),
        0,
        Ok(ObservationResult::CompanionError(
            "Observation returned HTTP 404".into(),
        )),
    );
    assert!(s.companion.is_none());
    assert!(s.detail.is_none());
    assert!(!s.can_observe());
}

#[test]
fn footer_shows_companion_heartbeat_version_separately_from_rc2_components() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = App::new(
        "p".into(),
        "/tmp/test".into(),
        crate::tui::state::ToolVersions {
            mem_cli: "3.1.0-rc.2".into(),
            mem_service: "3.1.0-rc.2".into(),
            watch_manager: "3.1.0-rc.2".into(),
            memory_watch: "3.1.0-rc.2".into(),
        },
        false,
        codifix_config::Profile::Prod,
        tx,
    );
    app.conversations = state();
    let mut heartbeat = status();
    heartbeat.version = Some("3.1.0-rc.3".into());
    heartbeat.exchange_access = false;
    app.conversations.receive_observation(
        scope("p"),
        0,
        Ok(ObservationResult::Companion(heartbeat)),
    );

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal
        .draw(|frame| crate::tui::render::draw(frame, &app))
        .unwrap();
    let row = |y| {
        (0..80)
            .map(|x| terminal.backend().buffer()[(x, y)].symbol())
            .collect::<String>()
    };
    assert!(row(22).contains("TUI v3.1.0-rc.2"));
    assert!(row(22).contains("Service v3.1.0"));
    assert!(row(23).contains("Companion v3.1.0-rc.3 fresh"));

    app.conversations.receive_observation(
        scope("p"),
        0,
        Ok(ObservationResult::CompanionError("offline".into())),
    );
    terminal
        .draw(|frame| crate::tui::render::draw(frame, &app))
        .unwrap();
    let footer = terminal.backend().buffer().content()[23 * 80..]
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(footer.contains("Companion v3.1.0-rc.3 unavailable"));
}

#[tokio::test]
async fn observation_reads_heartbeat_without_polling_exchanges_on_other_tabs() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = App::new(
        "p".into(),
        "/tmp/test".into(),
        crate::tui::state::ToolVersions {
            mem_cli: "test".into(),
            mem_service: "test".into(),
            watch_manager: "test".into(),
            memory_watch: "test".into(),
        },
        false,
        codifix_config::Profile::Prod,
        tx,
    );
    app.active_tab = TabKind::Project;
    let api = ApiClient::new(reqwest::Client::new(), serde_json::from_value(json!({"service":{"bind_addr":"127.0.0.1:1"},"database":{"url":"postgresql://unused/unused"}})).unwrap());
    app.observation_tick(&api);
    assert!(app.conversations.companion_busy);
    app.conversations.companion = Some(status());
    app.observation_tick(&api);
    assert!(!app.conversations.exchange_busy);
}

#[test]
fn directional_panes_follow_actual_sender_and_keep_timestamp_and_identity() {
    for direction in ["outgoing", "incoming"] {
        let mut s = state();
        s.detail = Some(live_item(
            8,
            direction,
            &[
                (1, "request", "Question"),
                (2, "clarification", "Clarify"),
                (3, "answer", "Details"),
                (4, "result", "Reply"),
            ],
        ));
        let view = panes::agent(&s, false);
        let outgoing = view
            .turns
            .iter()
            .flat_map(|turn| &turn.outgoing)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let incoming = view
            .turns
            .iter()
            .flat_map(|turn| &turn.incoming)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(outgoing.contains("workshop"));
        assert!(incoming.contains("homelab"));
        let (request, reply) = if direction == "outgoing" {
            (&outgoing, &incoming)
        } else {
            (&incoming, &outgoing)
        };
        assert!(request.contains("Question") && request.contains("Details"));
        assert!(reply.contains("Clarify") && reply.contains("Reply"));
        assert!(request.contains("1970-01-01 00:00:01Z"));
    }
}

#[test]
fn rendered_messages_have_distinct_sender_timestamp_and_body_styles() {
    use crate::tui::theme::Theme;
    use ratatui::style::Modifier;

    let mut state = state();
    state.detail = Some(live_item(
        9,
        "outgoing",
        &[
            (1, "request", "Check status"),
            (2, "clarification", "Which node?"),
            (3, "answer", "The first one"),
        ],
    ));
    for (width, height) in [(80, 24), (120, 34)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                panes::draw(frame, panes::agent(&state, false), area, 0);
            })
            .unwrap();
        let cells = terminal.backend().buffer();
        let locate = |text: &str| {
            for y in 0..height {
                let row: String = (0..width).map(|x| cells[(x, y)].symbol()).collect();
                if let Some(byte) = row.find(text) {
                    return (row[..byte].chars().count() as u16, y);
                }
            }
            panic!("Missing {text} at {width}x{height}");
        };
        let local = locate("workshop");
        let peer = locate("homelab");
        let time = locate("1970-01-01 00:00:01Z");
        let body = locate("Check status");
        assert!(local.0 < width / 2 && peer.0 > width / 2);
        assert_eq!(time.1, local.1);
        assert_eq!(body.1, local.1 + 1);
        assert_eq!(locate("The first one").1, body.1 + 2);
        assert_eq!(cells[local].fg, cells[locate("Outgoing")].fg);
        assert_eq!(cells[peer].fg, cells[locate("Incoming")].fg);
        assert_ne!(cells[local].fg, cells[peer].fg);
        assert!(cells[local].modifier.contains(Modifier::BOLD));
        assert_eq!(cells[time].fg, Theme::MUTED);
        assert_eq!(cells[body].fg, Theme::TEXT);
        assert_ne!(cells[local].bg, cells[body].bg);
    }
}

#[test]
fn directional_panes_reach_long_tails_at_approved_viewport_sizes() {
    for (width, height) in [(120, 24), (80, 14), (1, 1)] {
        let mut s = state();
        let body = format!("{} FINAL_REPLY", "long message ".repeat(300));
        s.detail = Some(live_item(
            9,
            "outgoing",
            &[(1, "request", "Question"), (2, "result", &body)],
        ));
        let view = panes::agent(&s, false);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|f| {
                let area = f.area();
                let end = view.limit(area);
                panes::draw(f, view, area, end);
            })
            .unwrap();
        if width > 1 {
            let text = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains("FINAL_REPLY"));
            assert!(text.contains("Outgoing"));
            assert!(text.contains("Incoming"));
            assert!(
                !text.contains("Question"),
                "the short question must scroll with the reply"
            );
        }
    }
}

#[test]
fn directional_inbox_hides_retained_detail_without_human_session() {
    let mut s = state();
    s.inbox.detail = Some(json!({"messages":[{"role":"human","body":"private sentinel"}]}));
    let view = panes::inbox(&s);
    assert!(view.turns.is_empty());
    assert!(
        !view
            .notices
            .iter()
            .any(|line| line.to_string().contains("private sentinel"))
    );
}

#[test]
fn inbox_context_does_not_claim_messages_are_empty() {
    let detail = json!({"conversation":{"title":"Review"},"members":[],"messages":[{"role":"human","body":"hello"}],"tasks":[{"id":"task","status":"waiting","objective":"Inspect"}]});
    let context = render::inbox_context_lines(&detail)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(context.contains("Review") && context.contains("Inspect"));
    assert!(!context.contains("No messages returned") && !context.contains("Messages ("));
}

#[test]
fn directional_messages_preserve_newlines_and_code_indentation() {
    let mut s = state();
    s.detail = Some(live_item(
        9,
        "outgoing",
        &[
            (
                1,
                "request",
                "Config:\n  nested:\n    enabled: true\n\nend\u{1b}",
            ),
            (2, "result", "Code:\n    if ready:\n        return True"),
        ],
    ));
    let view = panes::agent(&s, false);
    let outgoing = view
        .turns
        .iter()
        .flat_map(|turn| &turn.outgoing)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let incoming = view
        .turns
        .iter()
        .flat_map(|turn| &turn.incoming)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert_eq!(
        &outgoing[1..],
        &["Config:", "  nested:", "    enabled: true", "", "end�"]
    );
    assert_eq!(
        &incoming[1..],
        &["Code:", "    if ready:", "        return True"]
    );
}

#[tokio::test]
async fn escape_leaves_companion_focus_before_shell_navigation() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = App::new(
        "p".into(),
        "/tmp/test".into(),
        crate::tui::state::ToolVersions {
            mem_cli: "test".into(),
            mem_service: "test".into(),
            watch_manager: "test".into(),
            memory_watch: "test".into(),
        },
        false,
        codifix_config::Profile::Prod,
        tx,
    );
    let api = ApiClient::new(reqwest::Client::new(), serde_json::from_value(json!({"service":{"bind_addr":"127.0.0.1:1"},"database":{"url":"postgresql://unused/unused"}})).unwrap());
    app.active_tab = TabKind::Watchers;
    app.watchers.companion_focus = true;
    assert!(app.conversations_key(KeyEvent::from(KeyCode::Esc), &api));
    assert!(!app.watchers.companion_focus);
    assert!(!app.conversations_key(KeyEvent::from(KeyCode::Esc), &api));
}

/// Capture physical rows, keeping the two terminal columns distinct.
fn paired_screen(
    state: &ConversationsState,
    live: bool,
    width: u16,
    height: u16,
    scroll: usize,
) -> Vec<[String; 2]> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| panes::draw(frame, panes::agent(state, live), frame.area(), scroll))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            [0..width / 2, width / 2..width].map(|xs| xs.map(|x| buffer[(x, y)].symbol()).collect())
        })
        .collect()
}

#[test]
fn interleaved_replies_share_body_baselines_after_wrap_resize_and_scroll() {
    let mut s = state();
    let long = format!("A-QUESTION {} A-END", "several wrapped words ".repeat(7));
    let mut a = live_item(
        1,
        "outgoing",
        &[(1, "request", &long), (9, "result", "A-RESULT")],
    );
    let mut b = live_item(
        2,
        "incoming",
        &[(2, "request", "B-QUESTION"), (6, "result", "B-RESULT")],
    );
    // Both tasks involve the same peer. Its long name wraps the header on only one side.
    a.exchange.peer = "a peer with a lengthy display name".repeat(2);
    b.exchange.peer = a.exchange.peer.clone();
    let c = live_item(3, "outgoing", &[(7, "request", "PENDING")]);
    let d = live_item(4, "outgoing", &[(8, "result", "ORPHAN")]);
    s.live.accept(batch(vec![d, a, c, b], None), None);
    for width in [80, 95, 120] {
        let screen = paired_screen(&s, true, width, 50, 0);
        let find = |term: &str, col: usize| {
            screen
                .iter()
                .position(|row| row[col].contains(term))
                .unwrap()
        };
        assert_eq!(find("A-QUESTION", 0), find("A-RESULT", 1));
        assert_eq!(find("B-RESULT", 0), find("B-QUESTION", 1));
        assert!(find("A-END", 0) > find("A-RESULT", 1));
        assert!(
            screen[find("PENDING", 0)][1]
                .trim_matches(['│', ' '])
                .is_empty()
        );
        assert!(
            screen[find("ORPHAN", 1)][0]
                .trim_matches(['│', ' '])
                .is_empty()
        );
        // Start a small viewport one physical line above the A pair's bodies.
        let offset = find("A-QUESTION", 0).saturating_sub(3);
        let clipped = paired_screen(&s, true, width, 6, offset);
        assert!(
            clipped
                .iter()
                .any(|r| r[0].contains("A-QUESTION") && r[1].contains("A-RESULT"))
        );
    }
}

#[test]
fn clarification_rounds_and_task_result_each_align_with_their_question() {
    let mut s = state();
    s.detail = Some(live_item(
        1,
        "incoming",
        &[
            (1, "request", "MAIN"),
            (2, "clarification", "SUPERSEDED"),
            (3, "clarification", "FIRST"),
            (4, "answer", "ONE"),
            (5, "clarification", "SECOND"),
            (6, "answer", "TWO"),
            (7, "result", "FINAL"),
        ],
    ));
    let rows = paired_screen(&s, false, 80, 30, 0);
    for (left, right) in [("FINAL", "MAIN"), ("FIRST", "ONE"), ("SECOND", "TWO")] {
        assert!(
            rows.iter()
                .any(|r| r[0].contains(left) && r[1].contains(right))
        );
    }
    assert!(
        rows.iter()
            .any(|r| r[0].contains("SUPERSEDED") && r[1].trim_matches(['│', ' ']).is_empty())
    );
}
