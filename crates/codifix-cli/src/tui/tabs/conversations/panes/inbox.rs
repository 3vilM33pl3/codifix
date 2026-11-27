// SPDX-License-Identifier: AGPL-3.0-or-later
//! Only explicit reply parents align inbox messages; a root is not a parent.
use super::*;
use std::collections::HashMap;

fn role(message: &serde_json::Value) -> Option<&str> {
    message.get("role").and_then(serde_json::Value::as_str)
}
fn field<'a>(message: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    message.get(key).and_then(serde_json::Value::as_str)
}
fn message_indices(messages: &[serde_json::Value]) -> HashMap<&str, Option<usize>> {
    let mut by_id = HashMap::new();
    for (index, message) in messages.iter().enumerate() {
        if let Some(id) = field(message, "id") {
            // An ambiguous id cannot establish a parent.
            by_id
                .entry(id)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(index));
        }
    }
    by_id
}

fn parent(
    messages: &[serde_json::Value],
    by_id: &HashMap<&str, Option<usize>>,
    child: usize,
) -> Option<usize> {
    let message = &messages[child];
    let id = field(message, "reply_to_message_id")?;
    let index = (*by_id.get(id)?)?;
    let candidate = &messages[index];
    let opposite = matches!(
        (role(candidate), role(message)),
        (Some("human"), Some("specialist")) | (Some("specialist"), Some("human"))
    );
    let earlier = candidate
        .get("sequence")
        .and_then(serde_json::Value::as_i64)
        .zip(message.get("sequence").and_then(serde_json::Value::as_i64))
        .is_some_and(|(a, b)| a < b);
    (opposite
        && earlier
        && field(candidate, "root_id").is_some()
        && field(candidate, "root_id") == field(message, "root_id")
        && field(candidate, "conversation_id").is_some()
        && field(candidate, "conversation_id") == field(message, "conversation_id"))
    .then_some(index)
}
fn rows(message: &serde_json::Value) -> Vec<Line<'static>> {
    let speaker = field(message, "member_id").unwrap_or(if role(message) == Some("human") {
        "human"
    } else {
        "unknown participant"
    });
    message_rows(
        speaker,
        format!(
            "{} · #{} · {}",
            value(message, "created_at"),
            value(message, "sequence"),
            value(message, "delivery")
        ),
        field(message, "body").unwrap_or("unknown"),
        match role(message) {
            Some("human") => OUTGOING,
            Some("specialist") => INCOMING,
            _ => Theme::MUTED,
        },
    )
}
fn append(turn: &mut Turn, message: &serde_json::Value) {
    if role(message) == Some("human") {
        turn.outgoing.extend(rows(message));
    } else {
        turn.incoming.extend(rows(message));
    }
}
pub(super) fn append_inbox_messages(panes: &mut Panes, messages: &[serde_json::Value]) {
    let by_id = message_indices(messages);
    let mut has_replies = vec![false; messages.len()];
    let parents = (0..messages.len())
        .map(|child| parent(messages, &by_id, child))
        .collect::<Vec<_>>();
    for &parent in parents.iter().flatten() {
        has_replies[parent] = true;
    }
    for (index, message) in messages.iter().enumerate() {
        if !matches!(role(message), Some("human" | "specialist")) {
            panes.notices.extend(rows(message));
            continue;
        }
        if let Some(parent) = parents[index] {
            // A question with several replies is repeated so each pair starts together.
            // A reply that becomes a question appears again in its child's pair.
            let mut turn = Turn::default();
            append(&mut turn, &messages[parent]);
            append(&mut turn, message);
            panes.turns.push(turn);
        } else if !has_replies[index] {
            let mut turn = Turn::default();
            append(&mut turn, message);
            panes.turns.push(turn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn message(
        id: &str,
        root: &str,
        role: &str,
        sequence: i64,
        parent: Option<&str>,
    ) -> serde_json::Value {
        // Field names and nullability match serialized codifix_inbox::Message.
        json!({"id":id,"conversation_id":"conversation","sequence":sequence,
            "role":role,"member_id":if role == "human" { None } else { Some("member") },
            "body":format!("body {id}"),"format":"plain","artifact":null,
            "created_at":"2026-11-27T10:00:00Z","delivery":"confirmed",
            "root_id":root,"recipient_member_ids":["member"],"reply_to_message_id":parent})
    }
    fn text(rows: &[Line<'static>]) -> String {
        rows.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }
    #[test]
    fn explicit_parents_align_each_pair_and_repeat_intermediate_questions() {
        let mut panes = Panes::default();
        append_inbox_messages(
            &mut panes,
            &[
                message("q", "q", "human", 1, None),
                message("a", "q", "specialist", 2, Some("q")),
                message("b", "q", "specialist", 3, Some("q")),
                message("clarification", "q", "human", 4, Some("a")),
                message("answer", "q", "specialist", 5, Some("clarification")),
            ],
        );
        assert_eq!(panes.turns.len(), 4);
        assert!(text(&panes.turns[0].outgoing).contains("body q"));
        assert!(text(&panes.turns[1].outgoing).contains("body q"));
        assert!(text(&panes.turns[2].incoming).contains("body a"));
        assert!(text(&panes.turns[3].outgoing).contains("body clarification"));
        assert!(text(&panes.turns[3].incoming).contains("body answer"));
    }
    #[test]
    fn legacy_and_missing_parents_do_not_guess_from_root_or_order() {
        let mut panes = Panes::default();
        append_inbox_messages(
            &mut panes,
            &[
                message("q", "q", "human", 1, None),
                message("a", "q", "specialist", 2, None),
                message("b", "q", "specialist", 3, Some("missing")),
                message("system", "q", "system", 4, None),
            ],
        );
        assert_eq!(panes.turns.len(), 3);
        assert!(panes.turns[0].incoming.is_empty());
        assert!(panes.turns[1].outgoing.is_empty());
        assert!(panes.turns[2].outgoing.is_empty());
        assert!(text(&panes.notices).contains("body system"));
    }
    #[test]
    fn invalid_parent_relationships_remain_one_sided() {
        let parent = |messages: &[serde_json::Value], child| {
            super::parent(messages, &message_indices(messages), child)
        };
        let q = message("q", "q", "human", 1, None);
        let mut a = message("a", "q", "specialist", 2, Some("q"));
        a["conversation_id"] = json!("another");
        assert_eq!(parent(&[q.clone(), a], 1), None);
        assert_eq!(
            parent(
                &[q.clone(), q, message("a", "q", "specialist", 2, Some("q"))],
                2
            ),
            None
        );
        assert_eq!(
            parent(
                &[
                    message("q", "q", "human", 2, None),
                    message("a", "q", "specialist", 1, Some("q"))
                ],
                1
            ),
            None
        );
    }
}
