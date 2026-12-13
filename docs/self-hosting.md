# Self-hosting Kirzner

Kirzner is a single-user, local-first workspace. By default it binds to
`127.0.0.1`, and its local HTTP boundary is not an authentication system.
**Never expose Kirzner directly to the public internet without adding
authentication.** Keep it on loopback, or place it on a private tailnet or
behind an authenticated reverse proxy.

## Install and configure

Build the frontend with `npm --prefix frontend ci` and
`npm --prefix frontend run build`, then run `cargo run --locked`. Rust 1.95.0
and Node 22.12+ are required. The server prints its local URL on startup.

| Variable | Purpose | Default |
| --- | --- | --- |
| `KIRZNER_DATA_DIR` | SQLite database and application data | `$XDG_DATA_HOME/kirzner`, then `~/.local/share/kirzner`, then `data` |
| `KIRZNER_PORT` | Local HTTP port | `4317` |
| `KIRZNER_FRONTEND_DIR` | Built frontend directory | `frontend/dist` |
| `KIRZNER_ALLOWED_ORIGINS` | Comma-separated additional browser origins | Empty |
| `KIRZNER_PUBLIC_BASE_URL` | Public HTTPS origin used to derive OAuth callback URLs | Unset |
| `KIRZNER_X_REDIRECT_URI` | Explicit X OAuth callback URL | Unset |
| `KIRZNER_LINKEDIN_REDIRECT_URI` | Explicit LinkedIn OAuth callback URL | Unset |
| `KIRZNER_BROWSER_PREFILL_SCRIPT` | Path to the browser pre-fill script | Detected from the checkout or install layout |
| `KIRZNER_PLAYWRIGHT_CORE_PATH` | Path to the installed `playwright-core` package | Detected from the checkout or install layout |
| `KIRZNER_WECHAT_PROXY_URL` | Optional proxy for WeChat API requests | Unset |

### Credential key files

On Unix, create a private key file as the account that runs Kirzner. If you
already have an encrypted credential store, copy your existing key value into
the new file and remove the old master-key settings from the service environment.
Generate a key only for a new store.

```sh
mkdir -p "$HOME/.config/kirzner"
(umask 077; set -C; openssl rand -hex 32 > "$HOME/.config/kirzner/master-key")
kirzner --master-key-file "$HOME/.config/kirzner/master-key"
```

Use the same flag for CLI commands that unlock credentials. When rotating,
pass the new key as `--master-key-file` and the old key as
`--master-key-previous-file` to `kirzner credentials rotate-kek`. See the
[rotation procedure](credentials.md#3-master-key-and-zero-loss-rotation).

Without explicit flags, Kirzner reads `kirzner-master-key` and the optional
`kirzner-master-key-previous` from systemd's `$CREDENTIALS_DIRECTORY`.
If you configure a key, an invalid or missing file prevents the server from
starting. With no key source configured, the server can run manual workflows.

`kirzner credentials list` validates access to the selected workspace before
returning credential metadata. For an interactive check, use the service's
`KIRZNER_DATA_DIR` and pass `--master-key-file` as the account that owns the
files. In the service, check the files delivered by `LoadCredential=` in
`CREDENTIALS_DIRECTORY`. A key mismatch means you should check both the
selected workspace and which keys the process loaded, especially if the active
key was recently rotated.

On Unix, key files and `kirzner.sqlite3` must be regular files owned by the
effective user running Kirzner, with no group or other permission bits.
Modes `0400` and `0600` are valid for key files. The database needs `0600`
for normal reads and writes. Kirzner creates a new database with mode `0600`
and any missing parent directories with mode `0700`. An unsafe database path,
mode, or owner results in a credential database error before SQLite opens it.
Before upgrading, stop Kirzner, check the database owner and run
`chmod 600 /path/to/kirzner.sqlite3` if needed. Keep the data directory under
the service account's control so other users cannot replace SQLite files.

### systemd example

```ini
[Service]
User=kirzner
DynamicUser=no
StateDirectory=kirzner
StateDirectoryMode=0700
Environment=KIRZNER_DATA_DIR=/var/lib/kirzner
Environment=KIRZNER_FRONTEND_DIR=/usr/local/share/kirzner/dist
LoadCredential=kirzner-master-key:/etc/credstore/kirzner-master-key
ExecStart=/usr/local/bin/kirzner
ProtectHome=yes
ProtectSystem=strict
NoNewPrivileges=yes
```

Check the owner and mode of the **delivered** credential file. Some systemd
versions and mounts deliver a root-owned file with a read ACL for the service
account. For those units, use an explicit service-owned key file (mode `0600`)
in a private directory outside the home filesystem. Remove `LoadCredential=`
and add `--master-key-file /etc/kirzner/private/master-key` to `ExecStart=`.

Manual handoffs work right away. Bluesky publishing works after you connect a
Bluesky app password in **Credentials**, or supply `BLUESKY_HANDLE` and
`BLUESKY_APP_PASSWORD` to `kirzner campaign`. GitHub Releases use a GitHub
token through `kirzner campaign`. X and WeChat OA are optional and can be
connected later in **Credentials**.

## First workspace setup

Open `/settings` in the local UI to set a brand name, HTTPS site URL, publishing
channels, voice notes, and schedule notes. The same settings can be edited from
the CLI:

```sh
kirzner workspace settings show
kirzner workspace settings set --brand-name "Example Studio" \
  --site-url https://example.com --enabled-channels bluesky
```

## Agents

Issue an agent token with `kirzner credentials issue-token --scope agent
--actor <actor_id>`. The CLI prints a `kz_agent_` bearer token; keep it secret
and send it in the `Authorization: Bearer <token>` header. Agents can create a
workspace with `POST /api/workspace`, create articles with `POST /api/articles`,
and prepare publishing packages with `POST /api/articles/{id}/package`. The
`kirzner publish package` command creates a package from an approved experiment
for owner review. Drafts, packages, and items waiting for approval appear in
the publishing queue.

## Backup and restore

Use `scripts/backup.py` to make a consistent backup of the SQLite data. The
master key file must be backed up separately and restored with the same value
to decrypt stored credentials. Restore the data and key as the account that
runs Kirzner before starting the service.

## Deploy and rollback

For operator deployments, use `scripts/deploy-verify.sh` and the systemd user
service `kirzner.service`. This unit is provided by the operator; it is not
shipped in the repository. Keep the previous release available until the
verification script succeeds. If verification fails, restore the previous
release and restart the service with its existing data directory and master
key.

See [audience verification](audience-verification.md) for the live deployment
receipt and the delivery check for release announcements and exports.
