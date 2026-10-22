# Codifix 3.0.0 installed rollout — 22 October 2026

Mac and Monolith application services are upgraded to the published stable release. Trust instructions are prepared; no CA upgrade was executed by this rollout.

## Release binding

The deployed packages come from [v3.0.0](https://github.com/3vilM33pl3/codifix/releases/tag/v3.0.0), source `2fdaf43f5d24e4dfe28a0ad99468a62f7948af5e`. Fresh GitHub release API asset digests, `SHA256SUMS`, sidecars and the release inventory matched before installation.

| Artifact | SHA-256 |
| --- | --- |
| Linux amd64 Debian package | `212883c92e752ebd4b94e9fe72fa31d1bf5d553073bf2fe408f65b327634f8c6` |
| Mac ARM64 application-update package | `c7b43fb317ae8b44991dc8c9338a3a4d90c90a15a3a21917a642d0b4c2b83dbd` |
| Linux CLI executable | `df146b67b4e2295d558e6c447fc2f492a5eb1e0780ef9a1cb3e0b4814056d85c` |
| Linux federation gateway executable | `17678488a64be284362dec2d744f9c157ccba13488eca4d1fff9077ef6fe5164` |
| Release inventory | `21b181faac93934c7027731e1f33fd25d93ef40489b19015a8c6637a0190244e` |

The release contains no migrations beyond 85. The installation retains schema 85 and its original successful migration checksums. Package publication and this deployment are distinct events.

## Installed state and acceptance

| Surface | Result |
| --- | --- |
| Mac CLI, packaged Web/helpers and installed application payload | 3.0.0; all 47 installed payload files match the official package |
| Mac Workshop and Homelab | Health 3.0.0, database up, existing area identities, query results and original data preserved |
| Mac six current LaunchAgents | Running with new stable hash bindings; PostgreSQL was not restarted |
| Mac synchronized subscriptions | Both freshly caught up with no errors; observed Workshop cursor 3682 and Homelab 1077 |
| Mac installed Codifix skills | Nine stable copies; local source commit `029d344f`; preexisting dirty configuration preserved |
| Monolith CLI and resident managed watchers | 3.0.0; process digests match the verified package after restarting manager and existing watcher |
| Monolith Workshop, Homelab, General | Health 3.0.0, database up; running process digest and Web asset bytes match the package |
| Monolith federation gateway | Running process digest matches the package; signed identity/current Pull/writer-fence readiness and TLS hostname/chain verified |
| Monolith global Codifix skills | Nine stable copies, byte-identical to package; default upgrade dry-run reports all up to date |
| Monolith isolated development service | Stable executable and Web assets; existing dev profile advertises `3.0.0-dev`; separate `codifix_project_dev` database retained |
| Trust / CA | [Instructions prepared](ca-stable-upgrade.md), not executed; last recorded application remains rc.1 |

All three Monolith areas passed authenticated overview reads and genuine idempotent rollout capture writes. Workshop/Homelab retained multi-user unauthenticated denials; General retained its existing single-user access behavior. No authentication, federation, model, database role or credential policy was widened.

For Workshop, Homelab, General and the gateway, fresh custom-format database dumps were restored into separate disposable verification databases, and all 161 public-table counts matched. The verification databases were removed. The dev database was also restored and checked in an isolated, network-disabled temporary PostgreSQL container; only that owned verification container was removed.

Each area kept its original database/cluster identifiers, durable area UUID, configuration bytes, schema checksums and file/directory bind inodes. Post-startup knowledge/history/identity row-count checks passed. The HTTP health `instance_id` is a per-start random runtime identifier; `area_instance_id` is the stable binding to compare.

After the gateway restart, all three areas retained the fresh-space cursor 17 and zero sync failures. The retired space remained at cursor 23. Gateway credentials reported usable/healthy. Existing signed history, authority, space, member credentials, collection grants, TLS material, PDS and database containers were retained. The PDS refresh service and preexisting embedding timers are active.

## Development-service pin

The stable runtime is retained separately at:

`/home/olivier/.local/share/codifix/releases/3.0.0-2fdaf43f5d24`

The user service override is:

`~/.config/systemd/user/codifix-dev.service.d/30-stable-3.0.0.conf`

The only project dev-overlay change is `service.web_root` pointing to that stable Web tree. `CODIFIX_PROFILE=dev`, loopback listeners, disabled background/provider settings and the isolated database remain. The mutable `target/debug` source build is preserved. A later source-development task can explicitly remove this pin and restore its chosen Web path.

## Interactive client restart completed — 22 October 2026

Olivier explicitly requested restarting the remaining Monolith MCP bridges and
TUI after the installed rollout. That follow-up is now complete.

- The TUI was gracefully closed and reopened in its original tmux pane
  `homelab-0:2.4`, keeping the Homelab identity, working directory and shell.
  New PID `1396680` advertises 3.0.0.
- The managed Codex app-server was restarted through its supported daemon
  command after checking its loaded chat was idle with no background terminals.
  It reconnected that chat and started three stable MCP bridges. Its new PID is
  `1417550`; the configured Homelab and General MCP servers report connected,
  33 tools each and no tool error.
- The separate Monolith desktop client was closed with standard SIGTERM and
  relaunched with the same executable, working directory and recovered desktop
  session environment. Native quit shortcut had not closed it; no SIGKILL was
  used. The new native window/main PID `1452814` and backend `1453882` are
  healthy. Saved window and chat/sidebar state matched the private pre-restart
  snapshot. Six stable MCP bridges started through ordinary application restore.

The final inventory at 11:22 UTC found nine active MCP bridges, one TUI, two
managed watchers and four application/dev service processes. Every executable
matched the official stable CLI SHA-256 above. All twelve original rc.1 MCP
processes and the original TUI process are gone. Dormant connections are
reclaimed by the owning clients rather than artificially kept alive; opening
another saved chat uses the installed stable command.

Workshop, Homelab, General and the isolated dev endpoint remained healthy with
database up. Dev retains its expected 3.0.0-dev profile label. Gateway, Mac, CA,
routing, credentials and grants were not changed by this client restart.

Private evidence is under the Monolith recovery root's `client-restart/`:
`final-runtime-inventory.json`, `tui-result.json`,
`daemon-before-restart.json`, `daemon-after-status.json`,
`desktop-sigterm-result.json` and `service-health.json`.
The configuration reload API acknowledged a refresh, but did not replace the
resident bridges immediately; restarting their owners completed the requested
runtime transition without sending prompts to another chat.

Historical Memory Layer skill bundles in other repositories remain unchanged;
this rollout updates current installed Codifix bundles rather than repeating
the product rename.

## Recovery and evidence

Private Monolith evidence and matched recovery copies:

`/home/olivier/.local/state/codifix-stable-upgrade-20261022/`

This includes per-area and gateway original executable/Web/config/state/mounted credentials, database dumps/globals, container definitions, restore proofs, schema/count receipts and final runtime/auth/federation checks. The client executable, global skills and dev config/unit backups are retained separately there. Mounted executables and Web directory contents were updated only while their exact app container was stopped, retaining the existing bind inodes.

Private Mac evidence and recovery copies:

`/Users/olivier/Library/Application Support/codifix/upgrade-3.0.0-20261022/`

Mac recovery includes both custom dumps, old package files/executables/app, configuration/state/plists, baseline counts and validation receipt. Skill replacements also have the normal supported-upgrade backup.

Do not overwrite accepted post-upgrade work with old database backups. Inspect the actual phase and preserve accepted work for forward recovery. The Trust handoff has its own bounded recovery instructions.

## CA handoff

[CA Trust stable upgrade instructions](ca-stable-upgrade.md) contain exact ARM64 release hashes, current named-instance/finite-launcher bindings, actual restore/fingerprint verification, schema85/no-DDL checks, retained federation identities and credentials, scoped update/restart acceptance, rollback and a sanitized result format.

A private Notion draft is prepared at [CA Trust — Codifix 3.0.0 stable upgrade instructions](https://app.notion.com/p/4018990715f4810bb4e9da9e5fc87b5b). Its thirteen code blocks were read back and matched byte for byte. No CA access, CA execution, agent message or change to CURRENT ACTION was performed.
