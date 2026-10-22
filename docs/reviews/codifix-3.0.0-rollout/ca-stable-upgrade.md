# CA Trust: upgrade Codifix rc.1 to 3.0.0 stable

Instruction ID: `ca-codifix-stable-upgrade-20261022-v1`.
Prepared 22 October 2026 for the CA-local agent. Status: **prepared, not executed on CA**.

Olivier requested: “Let's upgrade everything to 3.0.0 stable, including the Mac and Monolith services, and prepare instructions for the CA agent to upgrade Trust.” This handoff is the requested preparation. The CA agent should execute it only when Olivier directs it to upgrade Trust. That direction authorizes the bounded application update below; no repeat application confirmation is needed during execution.

The target is the existing Trust application on `ca.metatao.net`. Use its existing console. Keep SSH masked/inactive. Preserve Step CA, OpenBao, PostgreSQL, firewall, certificate/signing keys, host authentication, model policy and service sandbox. Do not run the old Memory-to-Codifix reinstall, rename any database/role, import knowledge, retire federation again, re-enrol Trust, rotate credentials, replay retired queues or create new disclosure grants. No provider/model calls are part of acceptance.

## Current baseline and immutable bindings

Read [CURRENT ACTION](https://app.notion.com/p/3e78990715f48170a918f3f2c70277c9) and [RESULT INBOX](https://app.notion.com/p/3e78990715f481cd935ff0a897040e4e) first. The October 18 migration and October 19 federation closeout succeeded. Older instructions in those pages are history. Inspect the actual service before assuming paths or counts.

| Item | Last verified baseline |
| --- | --- |
| Host | Debian 12, ARM64/aarch64, glibc 2.36 |
| Service / application listener | `codifix@trust.service`; loopback `127.0.0.1:8091` |
| Named instance binary | `/opt/codifix/instances/trust/release/bin/codifix` |
| Persistent config / pinned hash | `/etc/codifix-instances/trust/codifix.toml`, `codifix.sha256` |
| Database | `codifix_trust`; PostgreSQL 17/trust, local port 5433 |
| Database / role OIDs | 16385 / 16384; verify locally rather than repairing drift |
| Schema | 85; runtime `database.migrations = "verify_only"` |
| Existing rc.1 executable SHA-256 | `c28797c1adc2eeab2d57fb3de39f339ffc637a7f673e3174a156e5adacb6714c` |
| Stable Trust publisher | `cc1bff80-d0e4-4687-9e62-9b8a5fe4bb16` |
| Distinct immutable import target | `9be66620-5710-4018-a2b8-e1f2ed2a43fa` |
| Fresh space / authority | `e9ba9b50-a888-467a-a894-6dc392402dd5` / `c863e242-647d-4f6a-b28f-ccc1612000ce` |
| Project | `b0618015-3923-41ba-a9ae-7607cf51dd2d` |
| Collection / revision | `8a65d2ac-1b3f-408d-8151-a4c25dd9b1b8` / 1 |
| Collection digest | `ef2e41c4444724d31d9f0993db5e2d8ce4934bb0912ff31c35241d8f7e9268e6` |
| Federation scope | Existing Pull, Publish, AskExpertise, AnswerExpertise memberships; existing project/principal grants; `local_human` only |
| Historic recovery evidence | `/var/lib/codifix-ca-upgrade-20261018.gg8swy7a`; `/var/lib/codifix-trust-federation-20261018.5eedvg9y` |

Keep the current publisher, collection, credentials, receipt keys, retained history and monotonic cursors. Cursor 17 was the October 19 observation, not a target to reset to. The retired space remains retired at its existing cursor. A null health `area_instance_id` is expected when `[area]` is absent; do not introduce one.

The current service's federation drop-in uses `run-instance %i %d --federation` and credentials:

- `federation.json:/etc/codifix-instances/trust/federation-20261018.json`
- `member-trust-20261018.token:/etc/codifix/trust-federation-20261018/member-trust-token`
- `gateway-ca-20261018.pem:/etc/codifix/trust-federation-20261018/ca.pem`

Retain those bindings and the existing exact gateway network allowlist. Do not replace the CA-specific drop-ins with the generic unit.

## 1. Authenticate and inspect the stable release before downtime

Use a root console, a new private directory and existing HTTPS trust. Record the directory in a private journal. On resumption use that directory and inspect completed effects; do not repeat a fresh cutover.

```bash
set -euo pipefail
umask 077
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
WORK=$(mktemp -d /var/lib/codifix-trust-stable-20261022.XXXXXX)
chmod 700 "$WORK"
cd "$WORK"
BASE=https://github.com/3vilM33pl3/codifix/releases/download/v3.0.0
for asset in codifix_3.0.0_arm64.deb codifix-3.0.0.tar.gz release-inventory.json SHA256SUMS; do
  curl --fail --location --proto '=https' --tlsv1.2 "$BASE/$asset" -o "$asset"
done
printf '%s  %s\n' \
  566d38d96f5110e32e3cfa50387709639185962625586249d76c2a6b9ea5e0db codifix_3.0.0_arm64.deb \
  982ce1b353ba982c093899ebd157698b472b6d1f9d0ddfeb0681292d020b4220 codifix-3.0.0.tar.gz \
  21b181faac93934c7027731e1f33fd25d93ef40489b19015a8c6637a0190244e release-inventory.json \
  8882f86fbb8651bf240c7e7e79af1d0b034f1436e8c589a8e6e6f401e92110e7 SHA256SUMS \
  | sha256sum --check --strict -
python3 - <<'PY'
import json
j=json.load(open("release-inventory.json"))
assert j["version"] == "3.0.0"
assert j["source_commit"] == "2fdaf43f5d24e4dfe28a0ad99468a62f7948af5e"
assets={x["name"]: x for x in j["artifacts"]}
assert assets["codifix_3.0.0_arm64.deb"]["sha256"] == "566d38d96f5110e32e3cfa50387709639185962625586249d76c2a6b9ea5e0db"
assert assets["codifix-3.0.0.tar.gz"]["sha256"] == "982ce1b353ba982c093899ebd157698b472b6d1f9d0ddfeb0681292d020b4220"
PY
dpkg-deb --field codifix_3.0.0_arm64.deb Package Version Architecture
mkdir package control source
dpkg-deb --extract codifix_3.0.0_arm64.deb package
dpkg-deb --control codifix_3.0.0_arm64.deb control
tar --list --gzip --file codifix-3.0.0.tar.gz > source-members.txt
# Inspect the list: one safe source root, no absolute/parent-traversal members.
tar --extract --gzip --file codifix-3.0.0.tar.gz --directory source --strip-components=1
printf '%s  %s\n' \
  e61e7fa7ba7e4ef699cf53fb91576fbbc6c4f1fefdbbb4e5444e0516adfd8443 \
  package/usr/bin/codifix | sha256sum --check --strict -
package/usr/bin/codifix --version
```

Require package `codifix`, Debian version `3.0.0`, architecture `arm64`, executable `codifix 3.0.0`. The artifact is unsigned and authenticated here through these explicit pinned hashes and the published release inventory. Do not fabricate a signature or turn off a signed-upgrade verifier. If download is unavailable, use the established CA-approved transfer route and perform the same checks; do not enable SSH or change egress.

Inspect the extracted `control/{preinst,postinst,prerm,postrm}` files when present. The published package stages files and reloads systemd; it does not start/restart named instances or migrate data. Compare package `usr/libexec/codifix/{run-instance,verify-instance-release}` and unit template with the current copies. Preserve any deployed instance-specific adapter and sandbox additions. Any meaningful delta must be understood before installation.

Prepare a package rollback before downtime. Download the exact prior rc.1 package or locate its verified retained copy:

```bash
curl --fail --location --proto '=https' --tlsv1.2 \
  https://github.com/3vilM33pl3/codifix/releases/download/v3.0.0-rc.1/codifix_3.0.0.rc.1_arm64.deb \
  -o "$WORK/rollback-rc1.deb"
printf '%s  %s\n' \
  9f6bd3b5ad4cf58423846ef8c7ab80138a1f62170edd4b8a7b24c3a55c2540dd \
  "$WORK/rollback-rc1.deb" | sha256sum --check --strict -
```

## 2. Bind and capture the current healthy installation

These are discovery leads, not permission to select another database. Bind the named service PID to its live executable, actual loaded config credential, database and socket through the existing local peer-admin route. Reject another host/area, unexpected schema, pending failed migrations or identity drift. Do not alter HBA, roles, passwords or PostgreSQL configuration.

```bash
systemctl show codifix@trust.service -p MainPID -p ActiveState -p SubState \
  -p FragmentPath -p DropInPaths -p ExecStart -p LoadCredential \
  > "$WORK/service-before-private.txt"
systemctl cat codifix@trust.service > "$WORK/unit-before-private.txt"
systemctl show step-ca.service openbao.service -p Id -p MainPID -p ActiveState \
  > "$WORK/protected-before.txt"
# Confirm the actual 17/trust cluster from pg_lsclusters; record its real postmaster.
pg_lsclusters > "$WORK/postgres-clusters-before.txt"
runuser -u postgres -- psql -X -w -h /run/postgresql -p 5433 \
  -d codifix_trust -v ON_ERROR_STOP=1 -At \
  -c 'SHOW data_directory;' > "$WORK/postgres-data-directory.txt"
head -n 1 "$(cat "$WORK/postgres-data-directory.txt")/postmaster.pid" \
  > "$WORK/postgres-pid-before.txt"
systemctl is-enabled ssh.service > "$WORK/ssh-enabled-before.txt" 2>&1 || true
systemctl is-active ssh.service > "$WORK/ssh-active-before.txt" 2>&1 || true
ss -ltn > "$WORK/listeners-before.txt"
curl -fsS --max-time 10 http://127.0.0.1:8091/healthz > "$WORK/health-before.json"
curl -fsS --max-time 10 https://ca.metatao.net/health > "$WORK/ca-before.json"
curl -fsS --max-time 10 https://secrets.metatao.net/v1/sys/health > "$WORK/bao-before.json"
PID=$(systemctl show codifix@trust.service -p MainPID --value)
test "$PID" -gt 0
readlink "/proc/$PID/exe" > "$WORK/executable-before.txt"
sha256sum "/proc/$PID/exe" > "$WORK/executable-before.sha256"
```

Capture current database OID/owner/runtime role OIDs, cluster system identifier, extensions, exact 85 SQLx rows/checksums, table/sequence inventory, project and canonical IDs, original memory history, attachment/state files, existing federation policy/grants/collections/outbox/cursors. Record expected dynamic startup/audit counters separately. Do not print credential values or record contents to Notion.

Use these existing admin tools only after confirming the binding:

```bash
runuser -u postgres -- psql -X -w -h /run/postgresql -p 5433 \
  -d codifix_trust -v ON_ERROR_STOP=1 -At \
  -c 'SELECT system_identifier FROM pg_control_system();' > "$WORK/cluster-before.txt"
runuser -u postgres -- psql -X -w -h /run/postgresql -p 5433 \
  -d codifix_trust -v ON_ERROR_STOP=1 -At > "$WORK/migrations-before.txt" <<'SQL'
SELECT version, success, encode(checksum,'hex')
FROM _sqlx_migrations ORDER BY version;
SQL
```

Validate all 85 successful migration SHA-384 checksums against the authenticated stable source's raw `migrations/*.sql` bytes. The stable release adds no migrations beyond 85. Require exact equality; **no migration command or history rewrite is expected**. Retain `verify_only`. If source and stored history disagree, stop and report the actual mismatch rather than applying DDL.

Enumerate Trust-only user CLI managers/watchers/other writers from their actual units and processes. Record active/enabled states, operator config/routing and offline state paths. Drain those writers before the matched backup; do not stop another area or CA infrastructure. Check no unresolved local outbox/offline payload would be lost. Existing ordinary writes may have increased counts since October 18.

## 3. Make and verify one fresh recovery set

Stop only the inventoried Trust writers, then the named application. Keep PostgreSQL, Step CA and OpenBao running.

```bash
systemctl stop codifix@trust.service
test "$(systemctl is-active codifix@trust.service || true)" = inactive
runuser -u postgres -- pg_dump -w -h /run/postgresql -p 5433 \
  --format=custom codifix_trust > "$WORK/trust-before.dump"
sha256sum "$WORK/trust-before.dump" > "$WORK/trust-before.dump.sha256"
pg_restore --list "$WORK/trust-before.dump" > "$WORK/restore-list.txt"
```

Confirm only known read/admin database sessions remain; never kill an unidentified client. Privately back up the entire existing named `release/` tree, exact `codifix.sha256`, persistent config and federation credentials, relevant units/drop-ins/launcher adapters, normal operator routing/client config/skills and inventoried attachment/offline/state paths. Preserve ownership, modes, ACLs and DynamicUser/private-directory layout. Never recursively chown to a guessed dynamic UID. Snapshot closed SQLite/DuckDB files only after their writers stop. Do not include CA signing material or OpenBao storage.


For the exact regular service paths established above, create the scoped archive while stopped. First confirm every listed path belongs to this Trust installation and add the separately inventoried Trust-only state/operator paths to a private path list; do not add a broad parent containing other services:

```bash
tar --acls --xattrs --numeric-owner -cpf "$WORK/named-trust-private.tar" \
  /opt/codifix/instances/trust/release \
  /etc/codifix-instances/trust \
  /etc/codifix/trust-federation-20261018 \
  /etc/systemd/system/codifix@trust.service.d \
  /usr/libexec/codifix/run-instance \
  /usr/libexec/codifix/verify-instance-release
sha256sum "$WORK/named-trust-private.tar" > "$WORK/named-trust-private.tar.sha256"
```

If any listed path has changed or is absent, bind its replacement from the effective unit before archiving. Include the exact package-managed template path and all actual instance drop-ins in the final manifest; these are leads rather than a wildcard backup. Keep the old release tree on the original filesystem as an additional rollback copy.

Record a manifest with hashes, source paths and current package version. Bind it to the database dump and IDs. The prior recovery sets remain preserved.

Perform a real restore into a new, explicitly named disposable Trust-only database, refusing collisions. Use `template0`, preserve ownership/ACL semantics and keep that clone unreachable by application services. For example, after verifying the local admin and database ownership:

```bash
CLONE="codifix_trust_restore_$(date -u +%Y%m%d%H%M%S)"
runuser -u postgres -- createdb -w -h /run/postgresql -p 5433 \
  --template=template0 --owner=codifix_trust --connection-limit=0 "$CLONE"
runuser -u postgres -- psql -X -w -h /run/postgresql -p 5433 \
  -d postgres -v ON_ERROR_STOP=1 \
  -c "REVOKE CONNECT ON DATABASE \"$CLONE\" FROM PUBLIC;"
# Only the peer-admin superuser can connect while its limit is zero.
# Keep the dump root-private; the root shell opens it before runuser.
runuser -u postgres -- pg_restore -w -h /run/postgresql -p 5433 \
  --exit-on-error --dbname="$CLONE" < "$WORK/trust-before.dump"
```

Compare every restored table's row count and deterministic content fingerprint, sequence state, 85 migration rows/checksums, project/canonical/history/receipt identities and grants with the stopped production baseline. Use the same order-independent, row-content-based fingerprint method for both databases, not timestamps or dump byte equality. Require complete equality, and retain the private proof. A dump listing is not restore verification.
The following root-run fingerprint helper streams each table in deterministic JSON row order into SHA-256 and records sequence values. It uses existing local peer-admin access and emits metadata only. It reads all application rows locally, so keep its output private and never paste it into Notion. Save it as `$WORK/fingerprint.py`:

```python
import hashlib, json, subprocess, sys
dbname=sys.argv[1]
base=["runuser","-u","postgres","--","psql","-X","-w",
      "-h","/run/postgresql","-p","5433","-d",dbname,
      "-v","ON_ERROR_STOP=1","-Atq"]
def query(sql):
    return subprocess.check_output(base+["-c",sql],text=True).splitlines()
def ident(s):
    return '"'+s.replace('"','""')+'"'
objects=query("""SELECT json_build_array(n.nspname,c.relname,c.relkind)::text
FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname NOT IN ('pg_catalog','information_schema')
  AND n.nspname NOT LIKE 'pg_toast%'
  AND c.relkind IN ('r','p','S') ORDER BY n.nspname,c.relname;""")
result={}
for record in objects:
    schema,name,kind=json.loads(record)
    table=ident(schema)+"."+ident(name)
    if kind=="S":
        result[schema+"."+name]={"sequence":query(
            "SELECT json_build_array(last_value,is_called)::text FROM "+table+";")}
    else:
        sql="COPY (SELECT to_jsonb(t)::text FROM "+table+" t ORDER BY to_jsonb(t)::text) TO STDOUT"
        proc=subprocess.Popen(base+["-c",sql],stdout=subprocess.PIPE)
        digest=hashlib.sha256(); rows=0
        for line in proc.stdout:
            digest.update(line); rows+=1
        if proc.wait()!=0: raise SystemExit("fingerprint query failed")
        result[schema+"."+name]={"rows":rows,"sha256":digest.hexdigest()}
print(json.dumps(result,sort_keys=True,indent=2))
```

Capture production while all writers are stopped, then restored clone with this same helper, and compare:

```bash
python3 "$WORK/fingerprint.py" codifix_trust > "$WORK/data-before.json"
python3 "$WORK/fingerprint.py" "$CLONE" > "$WORK/data-restored.json"
cmp "$WORK/data-before.json" "$WORK/data-restored.json"
```

If an existing background writer changes either result, identify and stop that specific Trust writer and take a fresh dump; do not accept inconsistent evidence or change row contents to force equality. After clone verification, fence the clone against new connections and retain its name/OID in the private receipt.
 Do not restore over live production or replay old records to fix a mismatch.

## 4. Replace the named release and installed CLI without changing config

Build a new root-owned sibling tree on the same filesystem as the current release. Existing ancestors and target must be real directories with no symlink components. Refuse an existing candidate/rollback directory rather than overwrite it.

```bash
RELEASE=/opt/codifix/instances/trust/release
STAGED=/opt/codifix/instances/trust/release.stable-20261022
PRIOR=/opt/codifix/instances/trust/release.rc1-20261022
test -d "$RELEASE"
test ! -L "$RELEASE"
test ! -e "$STAGED"
test ! -e "$PRIOR"
install -d -o root -g root -m 0755 "$STAGED/bin" "$STAGED/web"
install -o root -g root -m 0755 "$WORK/package/usr/bin/codifix" "$STAGED/bin/codifix"
cp -a "$WORK/package/usr/share/codifix/web/." "$STAGED/web/"
chown -R root:root "$STAGED"
chmod -R go-w "$STAGED"
printf '%s  %s\n' \
  e61e7fa7ba7e4ef699cf53fb91576fbbc6c4f1fefdbbb4e5444e0516adfd8443 \
  "$STAGED/bin/codifix" | sha256sum --check --strict -
"$STAGED/bin/codifix" --version
# Inspect the completed tree and package hooks before this installation.
dpkg --install "$WORK/codifix_3.0.0_arm64.deb"
/usr/bin/codifix --version
mv "$RELEASE" "$PRIOR"
mv "$STAGED" "$RELEASE"
install -o root -g root -m 0600 /dev/null \
  /etc/codifix-instances/trust/codifix.sha256.stable-20261022
printf '%s\n' e61e7fa7ba7e4ef699cf53fb91576fbbc6c4f1fefdbbb4e5444e0516adfd8443 \
  > /etc/codifix-instances/trust/codifix.sha256.stable-20261022
mv /etc/codifix-instances/trust/codifix.sha256.stable-20261022 \
  /etc/codifix-instances/trust/codifix.sha256
systemctl daemon-reload
```

Do not run an unrestricted apt repair if dependencies fail. Inspect the declared missing dependency and transaction first; no OS or protected-service upgrade belongs in this task.

Hash the unchanged application/federation configs, credential sources, allowlists and drop-ins before and after. Require equality. Only the release tree, installed package/tooling and pinned executable digest should change. The current config's `web_root` must still point at the new tree through the same `release/web` path. Do not temporarily change `read_only` or disable federation: preserve the already accepted behavior, with writers stopped until checks pass.

Before starting, repeat the bound database fingerprints and migrations comparison to establish that the update itself performed no database change. Validate effective systemd config still retains the finite launcher `--federation`, all LoadCredential entries, CA-specific denied paths, privilege restrictions and exact network destinations.

## 5. Start and accept the running product

```bash
systemctl start codifix@trust.service
systemctl is-active codifix@trust.service
curl -fsS --max-time 10 http://127.0.0.1:8091/healthz > "$WORK/health-stable.json"
PID=$(systemctl show codifix@trust.service -p MainPID --value)
test "$PID" -gt 0
readlink "/proc/$PID/exe" > "$WORK/executable-stable.txt"
printf '%s  %s\n' \
  e61e7fa7ba7e4ef699cf53fb91576fbbc6c4f1fefdbbb4e5444e0516adfd8443 \
  "/proc/$PID/exe" | sha256sum --check --strict -
```

Require health `3.0.0`, database up and schema85; process executable at the named stable path; unchanged database/role/cluster identities and original successful migration history. Check authenticated project browsing, the same original canonical/history and a local deterministic query with original citations. Compare unauthenticated and cross-project access outcomes with the fresh baseline and existing configured auth mode; retain all expected denials. Do not impose a new auth policy as part of the upgrade. Use already configured operator auth privately; do not put tokens in command-line arguments or Notion.

Retain original canonical `14e013ad-4b0d-4aca-a07b-9e1640220a6f`, version1, content digest `a5780f572e73e0f5ce8146af655512a3a5eaab7bc2dda5f2ec274257614abc0c`. Current historical counts may differ from October 18; compare the fresh stopped-writer baseline.

Check the existing federation status with the ordinary configured Trust CLI, inspecting `--help` for the exact version's syntax first. Require the same space, publisher, authority, memberships, collection revision/digest and project/principal grants; zero new sync failures, no unexpected queued/blocked work and a nondecreasing cursor. Existing startup/audit additions must be identified. The Trust operator's retained local grant excludes AskExpertise; inability to browse capabilities is expected and must not be “fixed” with a broader grant.

Restore only previously active/enabled Trust user managers/watchers and normal CLI/TUI routing. Ensure every restarted resident executable now matches stable3.0.0 and no active Trust process remains on the archived rc.1 inode. Refresh only already installed repo-local skills using the stable CLI's supported upgrade workflow; inspect its dry-run first and preserve local overrides.

Store one clearly labelled stable-upgrade completion memory through the normal configured Trust CLI as a write probe; verify its stored ID/history, without replacing an existing record. Do not delete the probe to conceal it. Check restart acceptance once more:

```bash
systemctl restart codifix@trust.service
systemctl is-active codifix@trust.service
curl -fsS --max-time 10 http://127.0.0.1:8091/healthz > "$WORK/health-after-restart.json"
systemctl show step-ca.service openbao.service -p Id -p MainPID -p ActiveState \
  > "$WORK/protected-after.txt"
head -n 1 "$(cat "$WORK/postgres-data-directory.txt")/postmaster.pid" \
  > "$WORK/postgres-pid-after.txt"
cmp "$WORK/postgres-pid-before.txt" "$WORK/postgres-pid-after.txt"
ss -ltn > "$WORK/listeners-after.txt"
curl -fsS --max-time 10 https://ca.metatao.net/health > "$WORK/ca-after.json"
curl -fsS --max-time 10 https://secrets.metatao.net/v1/sys/health > "$WORK/bao-after.json"
```

Confirm protected-service and PostgreSQL PIDs unchanged, SSH masked/inactive/no port22, no new public listener, and unchanged CA-specific sandbox denies under the actual service identity. Test denial without reading protected secret contents.

A new Workshop-to-Trust deterministic `local_human` question and exact replay can be coordinated after CA reports readiness, using the existing approved workflow and question scope. Do not infer a new fresh exchange succeeded merely because the prior request remains readable. If coordinator verification is pending, report local completion with that explicit limitation; never enable a model or new caller to force acceptance.

## 6. Rollback and interruption recovery

Keep a private phase journal. On interruption inspect actual service/process/package/release paths and the journal; a lost response is not proof a command failed. Never overwrite the prior release or rerun the old rename.

Because schema is unchanged, binary/tree rollback is available. If candidate acceptance fails, stop Trust-only writers and `codifix@trust`, preserve candidate logs/state and restore the exact rc.1 release directory plus backed-up pinned executable digest. Reinstall the verified `rollback-rc1.deb` if the system package/tooling needs reverting, retain the same config/drop-ins/credentials, reload systemd and start only the previously active jobs. Verify rc.1 health and live executable hash. Do not simply switch the hash without switching the executable.

**Do not restore a database snapshot over new local or federation work.** Binary rollback does not require a database restore. If a real data mutation/incompatibility is found, leave Trust writers stopped, preserve the failed candidate state and report exact status for bounded forward recovery. Database restoration is only from this run's matched verified set when no new work would be lost and after the actual effect is reviewed. Do not roll back gateway publication/cursors or overwrite accepted remote history.

## 7. Publish a sanitized CA result

Append a dated result to the body of [RESULT INBOX](https://app.notion.com/p/3e78990715f481cd935ff0a897040e4e), immediately before the final `CA_RESULT_END` marker, preserving all earlier history. Fetch the page again to verify persistence. Link that report from CURRENT ACTION and mark only this stable instruction's actual outcome. If the connector is unavailable, keep the result locally and report the limitation; do not change credentials or egress.

Report actual values in this shape; no credentials, connection strings, private memory/question/answer bodies or full logs:

```json
{
  "instruction_id": "ca-codifix-stable-upgrade-20261022-v1",
  "status": "COMPLETE | LOCAL_COMPLETE_COORDINATOR_CHECK_PENDING | ROLLED_BACK | BLOCKED | FAILED",
  "captured_at_utc": "actual timestamp",
  "source_commit": "2fdaf43f5d24e4dfe28a0ad99468a62f7948af5e",
  "package_sha256": "566d38d96f5110e32e3cfa50387709639185962625586249d76c2a6b9ea5e0db",
  "running_binary_sha256": "actual /proc/MainPID/exe SHA-256",
  "runtime_version": "actual health version",
  "schema_before_after": [85, 85],
  "migration_checksums_unchanged": "actual boolean",
  "database_role_cluster_ids_preserved": "actual boolean",
  "matched_backup_restore": "actual result and private manifest hash",
  "original_knowledge_history_state_preserved": "actual checks and explained differences",
  "config_credentials_grants_sandbox_unchanged": "actual checks",
  "local_reads_write_probe_restart": "actual result and completion-memory ID",
  "cli_tui_watchers_skills": "actual result",
  "federation": "actual binding/cursor/error/outbox/collection checks",
  "fresh_exchange": "actual result or explicitly pending",
  "protected_services_postgres_ssh": "actual unchanged-process/health/no22 checks",
  "private_evidence_location": "root-private non-secret path",
  "remaining_work": []
}
```

Do not claim CA execution from a Monolith or Mac check. Instruction publication is preparation; only the CA-local report and its readback establish execution.

## Sources used for this handoff

- [Stable release and compatibility limits](https://github.com/3vilM33pl3/codifix/releases/tag/v3.0.0).
- [Stable release inventory](https://github.com/3vilM33pl3/codifix/releases/download/v3.0.0/release-inventory.json); downloaded inventory hash independently matched above.
- [Prior completed Trust closeout](../codifix-rename/trust-federation-closeout.md).
- [Finite launcher and credential activation](../codifix-rename/ca-federation-activation.md).
- Existing CURRENT ACTION and RESULT INBOX, read on 22 October 2026.

