# Query Help

## Purpose
Ask questions against project memory and inspect the evidence, citations, timings, and graph connections behind the answer.

## Layout
- Question box: current or last submitted question.
- Answer: full-width answer, confidence, citations, evidence state, match count, and timing breakdown.
- Ranked evidence: full-width numbered memories, with cited results marked in brackets.
- Selected evidence: snippet, diagnostics, ranking reasons, graph context, canonical text, relationships and sources.

## Controls
- `Enter`: start a new empty question from Query.
- `?`: jump to Query and start a question from anywhere.
- While editing: `Enter` submits, `Esc` cancels, `Up/Down` restores cached query history.
- `j/k`: move through ranked evidence. `Shift+D`: delete selected result memory.
- `F6`: switch scroll focus between Answer and Selected evidence. The focused section heading is highlighted.
- `PgUp/PgDn`: scroll the focused section; `Home/End`: first/last line.

## Workflows
- Compare answer citations with numbered returned memories before trusting an answer.
- Use timing breakdown to locate slow lexical, semantic, graph, rerank, answer, or UI phases.
- Treat graph connections as retrieval explanations; citations still point to memories.

## Troubleshooting
- If evidence is insufficient, add or curate memory and ask again.
- If a restored history item is stale, press `Enter` to re-run it.
