# Review Tab

**Review** is the human gate for replacement proposals created by curation. It lets you compare the existing target with the candidate before canonical memory changes.

![Pending replacement proposals in the TUI](https://codifix.dev/images/tui/review-tab.png)

The list shows target, candidate, and similarity score. At wide widths the current target and proposed text appear side by side. At 80 columns they stack above the evidence. The target heading identifies whether the service data supplies full text, a preview or a summary. Evidence includes the proposal timestamp, type, score, policy and matching reasons. Approval creates a new immutable version; rejection leaves the existing memory unchanged.

## Controls

| Key | Action |
| --- | --- |
| `j` / `k`, arrows, `[` / `]` | Move through proposals |
| `PgUp` / `PgDn`, `Home` / `End` | Move quickly through the queue |
| `d` / `u` | Scroll the comparison and evidence down or up |
| `y` | Approve the selected proposal |
| `n` | Reject it |
| `p` | Cycle the replacement policy for future proposals |
| `r` | Refresh |
| `h` | Open help |

Use Review after curation or a meaningful `codifix remember` run. Do not approve a proposal merely because its score is high: the candidate still needs current, better-supported evidence.

See also: [Capture and curation](https://codifix.dev/docs/reference/cli/capture-curation).
