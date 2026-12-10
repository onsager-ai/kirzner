# CSDN desktop composer

In Kirzner, approve the CSDN package, then open **Manual override**. Choose
**Copy CSDN title** and **Copy CSDN Markdown**, or copy from the exported
package. Open the [CSDN Markdown editor](https://editor.csdn.net/md/) and paste
both fields. Filling the editor can persist a draft. Fill only when you are
ready to review and publish immediately. Review the fields and your edits in
CSDN, handle images, tags, category and cover there, and click **Publish**
yourself.

## Current boundary

The desktop extension and native host keep automatic fill locked. The workspace
can record owner approval of a proposal version and save a package snapshot.
The X Article publisher can verify original WebAuthn assertions and claim a
request once, but its approval challenge binds an X action, X destination and
X article bytes. The repository has no trusted producer of owner-verified
CSDN fill approvals and no independent verifier of the CSDN account active in
a selected browser tab. A matching rendered handle, URL or editor layout
supplies no account proof.

Rust tests exercise the CSDN fill challenge with the same original-assertion
verifier used for X. The synthetic challenge binds the fill action, attempt,
proposal version, review hash, exact editor origin and URL, stable account ID,
package digest, ordered asset digests, expiry and single-use request ID.
The tests reject altered fields, expired approvals and assertions for the
other operation. The browser fixture exercises SQLite claim and receipt
behavior separately. Its grant and account observation are synthetic.

Before enabling fill, connect a reviewed trusted approval producer and an
independent active-account verifier. The native host must verify the original
approval and bind the operation, exact attempt, version, reviewed hash,
account, HTTPS origin, editor destination, package and assets. It must confirm
the current approved SQLite attempt and its saved bytes, check for unresolved
effects, and atomically consume the expiring grant before releasing text.
Commit the consumed request ID and unresolved outcome in the same workspace
transaction. An X claim file cannot participate in that transaction.
The release and receipt must cover a crash or lost response by leaving an
unresolved outcome until an operator reconciles it. Integrate that receipt
with the existing attempt and preserve its original snapshot. A prepared
receipt describes the title and Markdown as prepared. Final owner edits need
a separately disclosed comparison, and a public URL needs a separate
owner-supplied publication record. This increment makes no production
workspace writes or draft releases through the native host.

An anonymous request to the public editor route returned HTTP 200 and the title
“写文章-CSDN博客”. That checks the route only. The editor selectors and save
events are exercised with an offline fixture. The signed-in editor, actual
autosave and active-account behavior are unverified. CSDN Copy works with the
normal local article package. Regenerating an older CSDN package can change its
digest because the checklist text is part of the package.

## Five-minute registration after owner authorization

Target Linux desktop with an unpacked Chrome or Chromium 120+ extension and
per-user native messaging support. Use standard unsandboxed browser packages
that read the paths below. Snap/Flatpak, macOS, Windows, managed profiles
blocking unpacked extensions, and mobile browsers are outside this guide.
Browser and host registration on an owner desktop are pending.

Have a reviewed commit, its extension files, and a Linux `kirzner` binary for
your architecture built from that commit. Verify the exact commit and binary
SHA-256 against hashes received from the trusted release or build channel.
Run `id -un` and `id -u` in the desktop terminal. Confirm they match the owner
OS account running Chrome/Chromium, that this UID differs from the agent OS
account, and that the agent has no write or privileged access to the owner
profile, installation or native host registry. Install from the owner account
without sudo. The registration is per OS user even if multiple browser
profiles share that user. Use a dedicated owner browser profile.

1. Copy the verified binary to `$HOME/.local/share/kirzner-csdn/kirzner` and
   the reviewed `frontend/csdn-composer` directory to
   `$HOME/.local/share/kirzner-csdn/extension`. Use an owner-only directory.
   Check UID and permissions with `stat -c '%u %a %n' <path>` and parent
   directories with `namei -l <path>`. The agent must have no write access
   anywhere along the install path. No workspace database, account credentials
   or approval keys are needed for this increment.
2. Save the two lines below as
   `$HOME/.local/share/kirzner-csdn/native-host`, then run
   `chmod 700 "$HOME/.local/share/kirzner-csdn/native-host"`. The binary must
   also be executable. The launcher forwards the Chrome-supplied caller
   identifier to the fixed local subcommand.

   ```sh
   #!/bin/sh
   exec "$(dirname "$0")/kirzner" csdn-native-host "$@"
   ```

3. Use `chrome://extensions` in the owner profile. Turn on **Developer mode**,
   select **Load unpacked** and choose the installed `extension` directory.
   Verify ID `liicegaikemacldahcggmdehleejdiac`, and pin the toolbar button.
   The manifest key keeps the ID stable across paths. Verify provenance
   separately because the ID identifies a registration, while the reviewed
   commit identifies its contents.
4. Save `ai.onsager.kirzner_csdn.json` under
   `${CHROME_CONFIG_HOME:-${XDG_CONFIG_HOME:-$HOME/.config}}/google-chrome/NativeMessagingHosts`
   for Chrome, or `chromium/NativeMessagingHosts` under the same config root
   for Chromium. Replace the example path with the absolute path to your
   installed launcher and keep the allowlist exactly one entry.

   ```json
   {
     "name": "ai.onsager.kirzner_csdn",
     "description": "Kirzner CSDN composer",
     "path": "/absolute/path/to/native-host",
     "type": "stdio",
     "allowed_origins": ["chrome-extension://liicegaikemacldahcggmdehleejdiac/"]
   }
   ```

5. From a blank tab, open the toolbar composer. Expect
   **Automatic fill is unavailable** and a disabled Fill button. A host
   unavailable message means the browser did not find or start the host.
   Verify registration and launcher paths in the owner account. This check
   requires no CSDN tab or login.

To roll back, remove the extension in `chrome://extensions`, close the review
window, delete the matching manifest from the per-user browser config, and
remove the owner installation directory. Use manual Copy in Kirzner. Inspect
CSDN itself for any draft created during use before attempting another fill.

## Fresh-profile synthetic offline acceptance

Use the exact PR head commit with Node 24, frontend dependencies from the
lockfile, Playwright Chromium, Python 3 with SQLite, and an available Linux
desktop display for Chromium. Run as a separate QA OS account with no owner
profile, credentials or real packages. This is a local fixture session for
QA, separate from the public repository's GitHub-hosted CI.

```sh
npm --prefix frontend ci
frontend/node_modules/.bin/playwright-core install chromium
node frontend/tests/csdn-composer.mjs --extension
```

The `--extension` run registers a mock native host and rewrites the extension
to use a synthetic origin and ID. It exercises fixture claims, receipts, the
editor DOM and temporary permission cleanup; it does not run the production
native host. To smoke-test the real locked host in a fresh profile, use a
separate QA OS account and the reviewed binary and unmodified extension from
the same commit. Follow registration steps 1–4 above under that QA account,
then start Chromium with a new profile, for example
`chromium --user-data-dir="$(mktemp -d)" about:blank`. In that profile's
Extensions page, load the unpacked extension from the reviewed commit. Open a
blank tab and click the composer. Expect **Automatic fill is unavailable** and
a disabled Fill button. This confirms the real launcher, caller check and
blocked status response work through native messaging. It needs no CSDN tab,
login, permission grant, workspace database or credentials. The production
host accepts only `status`; it cannot claim a draft or issue a receipt, so
filling and receipt behavior remain covered only by the synthetic fixture.

The command starts a clean profile with a throwaway extension ID and native
host registration under a temporary config directory. It intercepts the
editor navigation to a reserved `.invalid` origin and aborts other Web
requests. It uses a synthetic grant, key, account observation and SQLite
ledger. These inputs live only in the fixture. The owner build contains no
fixture mode, host registration or key.

For each printed case, open the synthetic composer from the toolbar, press
**Fill selected editor** and choose **Allow** if Chromium asks. If necessary,
pin the synthetic composer from the Extensions menu first. The runner checks
the title and Markdown, draft-save counter, Publish and upload sentinels,
preparation receipt or refusal, and permission removal. The enabled
fixture autosave listener counts two saves for initial fill. A matching fill
dispatches no events. A conflicting or missing editor field stays untouched.
When the fixture replaces the body after the title event, the receipt remains
`unknown`. Try closing the window or declining access before fill in a fresh
profile to verify no draft change, no sentinels and no retained origin
permission. The browser and scratch registration are removed when the command
ends.

GitHub CI can run `node frontend/tests/csdn-composer.mjs` without a desktop.
It exercises the same field function in a browser and the fixture's native
messaging frames and SQLite transitions, including expiry, tampering, account
mismatch and concurrent or repeated claims. It does not exercise the
extension permission prompt or a real CSDN account.
