# Query Tab

Use **Query** to ask a scoped question and inspect the ranked evidence behind the answer.

![Cited query answer and ranked memory results in the TUI](https://codifix.dev/images/tui/query-tab.png)

The workspace stacks Question, Answer, Ranked evidence and Selected evidence across the full terminal width. The result includes the answer, confidence, citations, timing, matching memories, ranking reasons, and graph context when a code graph is available. If configured LLM synthesis is unavailable or cannot cite valid evidence, the UI reports the deterministic fallback instead of hiding it.

## Controls

- Press `?` from any tab to open Query with a fresh question.
- On Query, press `Enter` to begin a question; type and press `Enter` again to run it.
- `Esc` cancels question input.
- `Up` / `Down` while editing restores session-local query history and its cached results; press `Enter` to run it again.
- `j` / `k` choose a returned memory; selecting another memory resets its evidence scroll position.
- `F6` switches scroll focus between Answer and Selected evidence. The highlighted section heading shows the current focus.
- `Page Up` / `Page Down` scroll the focused section; `Home` / `End` jump to its first or last line. Long answers, timing details, canonical text, relationships and sources remain reachable in small terminals.
- `h` opens help and `r` refreshes project state.

`/` is the global filter shortcut, not a query shortcut. Use Query when you need a question answered; use the global filter to narrow what a tab displays.

See also: [Daily workflow](https://codifix.dev/docs/daily-workflow) and [Query CLI](https://codifix.dev/docs/reference/cli/query-briefings).
