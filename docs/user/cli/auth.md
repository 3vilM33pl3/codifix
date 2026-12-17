# Authentication And Access

`codifix auth` inspects the current principal and administers service tokens and
explicit project memberships. Browser users sign in through Authentik; CLI,
TUI, watcher, relay, and MCP clients use a Codifix service token.

## Modes

- `single_user` is the default and preserves existing local installations. The
  configured `service.api_token` remains the installation-wide credential.
  Explicitly issued service tokens also work, limited to their current project
  permissions, expiry and revocation. Local browser session bootstrap is unchanged;
  OIDC is not needed to give an agent a scoped token. Invalid supplied tokens fail
  rather than falling back to the local owner or anonymous reader.
- `multi_user` enables Authentik OIDC browser sessions, scoped service
  principals, project memberships, and role checks. The legacy token is
  rejected unless `auth.multi_user_legacy_token_enabled = true` is set for a
  temporary bootstrap or migration window.

Role names are presets for explicit permission sets: `reader` can
inspect/query, `writer` adds capture, `operator` adds curation and loop runs,
and `admin` receives every permission. Authorization checks the resulting
permissions rather than comparing roles as an ordinal ladder. A global preset
applies to every project; a project membership applies only to its project,
and permissions from applicable grants are combined.

## Client Credential

Set the issued token in the client process:

```bash
export CODIFIX_CLIENT_TOKEN='mlt_...'
codifix auth whoami
codifix query --project memory --question 'What changed?'
```

`CODIFIX_CLIENT_TOKEN` takes precedence over `service.api_token`. Do not
write a multi-user service token into a repository or command history.

## Inspect Identity

```bash
codifix auth whoami
codifix auth whoami --json
```

The output includes principal ID, kind, role presets, expanded permissions,
and effective project access. A `401` means the credential is missing,
expired, revoked, or invalid. A `403` means the credential is valid but lacks
the required permission or project membership.

## Service Tokens

Only a global admin can create, list, or revoke tokens:

```bash
codifix auth token create \
  --name hermes \
  --project memory \
  --role writer \
  --ttl 30d

codifix auth token list
codifix auth token revoke <token-uuid-or-unique-prefix>
```

Creation makes a service principal and an initial project membership. The raw
`mlt_...` secret is displayed once; Codifix stores only its SHA-256 hash.
Store the secret in OpenBao or another secret manager before closing the output.
Use memberships to grant the same service principal access to more projects.

## Internal expertise answerer (installation operator)

Use this only when preparing the optional private federation answering worker.
It requires **global `system_admin`**, not a project administrator. It creates an
internal identity with exactly one project and explicit `memory_read` plus
`bundle_export` permissions. It issues no token or browser session and enables
no worker, space membership, collection consent or model destination.

Select the intended instance's private client configuration, verify its URL and
`auth whoami`, and retain two new UUIDs for the operation and principal. Do not
rely on the development default configuration for installation. First preview:

```sh
codifix --config /private/selected-instance/client.toml auth expertise-answerer \
  --request-id <stable-request-uuid> --principal <new-principal-uuid> \
  --project homelab --name 'Homelab deterministic answerer'
```

Inspect the project, name and IDs, then repeat the exact command with `--confirm`
to commit. `--json` returns machine-readable metadata without credentials. After
an ambiguous response, retry only the identical request and IDs. A changed or
revoked identity is rejected; replay cannot silently restore its access. The
principal, membership and protected authentication audit commit together. The
operation creates no project timeline event or background job.

The API is `POST /v1/auth/expertise-answerers` with
`{request_id, principal_id, project, name, confirmed: true}`. Browser calls require
CSRF/Origin checks. Read-only, evaluation and relay services reject it. Existing
global-admin principal/membership inventory shows the result; revoking its local
project membership stops answering. Do not add other project memberships or
change its reviewed identity through ordinary access-administration commands;
those changes require separate review and invalidate provisioning replay.

Next, independently review the local `answer-expertise` space grant, exact
collection/service grant and `expertise_principal` runtime binding as described
in [federation runtime](../federation-runtime.md#f1-private-expertise-opt-in).
Joining a space is not collection consent. Keep deterministic mode and empty
model destinations for the initial internal installation.

## Project Memberships

```bash
codifix auth membership grant \
  --principal <principal-uuid> \
  --project another-project \
  --role reader

codifix auth membership list
codifix auth membership revoke <membership-uuid>
```

Explicit memberships coexist with Authentik group mappings. Revoking an
explicit row does not remove access granted by a configured group rule.

## Browser Login

The bundled web UI redirects unauthenticated users to `/v1/auth/login`. Memory
Layer validates OIDC discovery metadata, signature, issuer, audience, state,
nonce, and PKCE before creating a 12-hour session by default. The provider
tokens are discarded. Browser writes also require a matching Origin and CSRF
value.

General API automation uses a scoped service token, not reused browser cookies.
The unreleased Mac onboarding candidate adds a separate browser-approved device
flow:

```bash
codifix auth login --company https://YOUR-COMPANY-MEMORY-ORIGIN --name "My Mac"
codifix projects available --company https://YOUR-COMPANY-MEMORY-ORIGIN
codifix auth logout --company https://YOUR-COMPANY-MEMORY-ORIGIN
```

The device secret remains in macOS Keychain or the current Windows user's
Credential Manager; it is not a general service-token
replacement and grants only explicitly approved onboarding scope. Separate
Codex/Claude disclosure grants remain required. Production releases without
these commands should retain service-token automation. See [Mac onboarding](../mac-onboarding.md)
for the guided first-run candidate and its outstanding native acceptance.

The Windows candidate uses non-roaming, current-user generic credentials, never
a plaintext fallback. Large private onboarding journals use bounded encrypted
chunks with a commit pointer and retry cleanup; the original value survives an
interrupted replacement. Native Windows round-trip and interruption tests are
part of candidate acceptance, not established by cross-compilation. Device
synchronization runs in that user's context, not the machine service account.

## Renew Company Device Access

Renew an approved device whose time-limited company grants have expired:

```bash
codifix auth renew --company https://YOUR-COMPANY-MEMORY-ORIGIN
# To print the approval URL and open it yourself:
codifix auth renew --company https://YOUR-COMPANY-MEMORY-ORIGIN --no-browser
```

Sign in at the exact company origin as the human who approved this device. Review
its existing device identity, every original project, and each original curated
upload permission. Confirm the same scopes to renew access for up to 30 days.
Current project permissions are checked again with every owner before activation.

Renewal retains the original device and machine principal, credential,
subscriptions, pinned trust, local databases, and queued uploads. It stores a
separate resumable challenge in the operating system credential store; it does
not overwrite the original enrollment. There is no need to log out, delete a
profile, rebuild a cache, or replace queued contribution identities.

If the command is interrupted or confirmation is uncertain, repeat the same
command to resume the saved challenge. After a challenge is definitively expired
or denied, request a fresh challenge while retaining the device:

```bash
codifix auth renew --company https://YOUR-COMPANY-MEMORY-ORIGIN --new-request
```

Do not replace a pending or uncertain challenge: retry its exact approval instead.
Revoked devices or credentials and disabled principals cannot be renewed. Changes
to the original scope, upload consent, manifest, registry, or subscription trust
require a separate reviewed workflow; renewal does not grant additional access.
An approval receipt does not itself mean synchronization has completed. Verify
both synchronization progress and owner acceptance receipts for queued uploads.

## Automatic Company Device Renewal

The company device page can enable automatic renewal for an existing approved
device. Sign in as the human who owns that device, review its exact projects and
existing offline and upload permissions, then explicitly enable automatic
renewal. The consent continues until you turn it off or access is no longer
eligible. It does not add projects, upload permissions, or model disclosure.

The company coordinator checks the standing consent and renews each 30-day lease
seven days before expiry. This runs on the coordinator, including while the
laptop is asleep, and retains the same device, credential, subscriptions, and
queued upload identities. Each attempt checks current owner permissions and
pinned trust again. Failed attempts are recorded and retried with bounded delay;
restart resumes retained work rather than inventing new authority.

The device page shows the lease expiry, next renewal time, last check, and any
renewal failure. You can turn automatic renewal off from the same page even when
the device is no longer eligible. Revoking the device or credential, disabling
the owning account, or changing the reviewed scope prevents renewal.

Automatic renewal extends a still-valid lease. If the coordinator remains
unavailable until a lease has already expired, use the manual `auth renew`
browser ceremony above. Automatic renewal never revives expired or revoked
authority.

### Upgrading a separately owned company database

Renewal adds migrations **0107–0108**. In `verify_only` deployments, the database
owner applies migrations before restarting the upgraded company service. Retain
the existing device credentials and project subscriptions. Automatic renewal
remains off until the owning human explicitly enables it in the device page.

If the service uses a separate runtime role, grant that role access to the new
tables. Replace `codifix_app` below with the deployment's existing runtime role;
run this as the schema owner after migration:

```sql
GRANT SELECT, INSERT, UPDATE ON
  onboarding_company_device_renewals,
  onboarding_company_device_renewal_outcomes,
  onboarding_company_device_automatic_heads,
  onboarding_company_device_automatic_checks TO codifix_app;
GRANT SELECT, INSERT ON
  onboarding_company_device_renewal_activations,
  onboarding_company_device_automatic_consents,
  onboarding_company_device_automatic_revocations,
  onboarding_company_device_automatic_attempts TO codifix_app;
```

Keep immutable histories without UPDATE or DELETE privileges, and keep the
runtime role unable to write `_sqlx_migrations`. The runtime also retains its
existing authentication, project and protected audit permissions. Restart the
service, enable renewal through the owning-human browser review, and verify that
the page records a successful worker check and the next due time. If a lease has
already expired, complete manual renewal first.

## OpenBao Pattern

OpenBao distributes the secret but is not a runtime dependency of Codifix:

```bash
bao kv put secret/codifix/hermes token='mlt_...'
export CODIFIX_CLIENT_TOKEN="$(bao kv get -field=token secret/codifix/hermes)"
codifix auth whoami
```

Keep human login in Authentik and machine-secret delivery in OpenBao. Do not
store Authentik client secrets or Codifix service tokens in source control.

## See Also

- [MCP Server](mcp.md)
- [Service Commands](service.md)
- [Web UI](../web-ui.md)
- [Authentication Architecture](../../developer/architecture/authentication.md)
