# Audience verification

Run `scripts/deploy-verify.sh` against the origin the workspace audience uses.
It requires the staged Duhem and browser journey gates for the exact qualifying
run and attempt. After switching versions, it checks four live HTML routes and
fetches their JavaScript and CSS entry assets. Stale routes, unexpected asset
bytes, redirects and missing assets trigger rollback. A successful deployment
keeps `live-verification.txt` alongside its private rollback manifest.

## Releases, posts and owner exports

At handoff, list every required output in a private plan for the approved
edition. Keep pending destinations in the plan without a `url` until their
actual URLs are available. Reconcile the plan's output IDs with the approved
handoff and the existing publishing and campaign records before calling
delivery complete. If the plan covers only an export or another subset, use
the receipt for those listed outputs. Every receipt declares
`scope: "listed-outputs"`. A zero exit verifies that list, and the CLI prints
the digest of the newly created private receipt.

On a CI-only development host, open the pinned verifier checkout on
`build-sg`. Start a separate checkout there if needed, using the full approved
verifier commit and absolute paths to the private files on that host. Install
the checkout's locked Playwright and its matching Chromium with Node 24.

```sh
umask 077
checkout=$(mktemp -d "$HOME/kirzner-verifier.XXXXXXXX")
git -C "$checkout" init -q
git -C "$checkout" fetch --depth=1 https://github.com/onsager-ai/kirzner.git "$verifier_commit"
git -C "$checkout" switch --detach FETCH_HEAD
cd "$checkout"
npm --prefix frontend ci --no-audit --no-fund
frontend/node_modules/.bin/playwright-core install chromium
receipt_dir=$(mktemp -d "$HOME/kirzner-audience.XXXXXXXX")
receipt="$receipt_dir/receipt.json"
node scripts/release-gate/verify-audience.mjs "$plan" "$receipt"
```

The corresponding Duhem VD is `qa/kirzner-audience.vd.yml`. Pass the absolute
paths as `checkout`, `plan` and `receipt` inputs. Use the pinned Duhem version
from the checks workflow, with a fresh receipt path for each invocation.

```sh
duhem run qa/kirzner-audience.vd.yml --no-env-file \
  --inputs "checkout=$checkout" --inputs "plan=$plan" \
  --inputs "receipt=$receipt_dir/vd-receipt.json" \
  --db "$receipt_dir/duhem.db" --reporter json
```

The VD rereads the receipt at completion and requires mode `0600`, the
current invocation's receipt digest, the plan digest and a verified result
for each listed output.

The plan's `edition` and full source `revision` identify the approved content
edition. Each entry of `outputs` has a unique `id`, a `url` once available and
one of these `kind` values.

- `release` uses the GitHub release permalink and the full expected product
  `commit`. The tag must resolve to that commit, including for annotated tags.
  Check the visible title and rendered notes as separate expectations.
- `wechat`, `x` and `bluesky` use the actual platform post permalinks. Scope the
  selectors to the indicated post's text and media, excluding navigation,
  avatars, replies and recommendations. Add an entry for each required post.
- `public-copy` uses the live site URL people receive, including paste-ready
  WeChat and X pages, a live README and other public copies. Include separate
  entries for all platform posts required by the handoff.
- `share-image` opens and decodes the actual delivered HTTPS image. Prepare the
  expectation from the approved source with
  `node scripts/release-gate/verify-audience.mjs --image-expectation /path/to/approved.png`.
  Use the resulting `width`, `height` and `pixelsSha256` in the sole entry of
  `images`. When there is no independently readable delivered image URL, leave
  that output unverified.

For page outputs, `content` is an array of `selector` and `sha256` pairs. Each
selector must resolve to exactly one visible element, for example
`main article h1` for a visible heading. Derive each digest from approved
rendered text using `textDigest` from `verify-audience.mjs` (Unicode NFC,
collapsed whitespace).
Content failures report the zero-based `selectorIndex` and, when observable,
the match count or a visibility diagnostic.
Set `imageSelector` to select the complete ordered list of actual `<img>`
elements for the content and `images` to the matching list of `width`,
`height` and expected `url` or meaningful `alt` for each image. Use a scoped
`imageSelector` and `images: []` for text-only outputs. Expect dimensions and
source identities as delivered by the platform. When no stable image identity
is observable, keep the output unverified. Inline checks confirm the browser
loaded and decoded each image, and compare dimensions and configured source
URL or alt text. The source URL may be the selected image URL or the final
URL after an image redirect. A same-size stale image at the same URL with
matching alt text can satisfy these assertions. Standalone `share-image`
checks also compare decoded pixels. Approved raw byte identity is a separate
check.

Use trusted plans for public HTTPS destinations. The normal CLI rejects IP
literals and local hostnames in the plan. It uses ordinary browser DNS and
subresource loading, so this is an input scope rule for operators. The
`--allow-loopback` switch is for synthetic HTTPS fixtures on `127.0.0.1`.
The verifier opens each destination in a clean browser session. Destination
redirects, login or challenge pages, unavailable outputs, stale revisions or
text, and failed or unexpected images prevent success. Exit 1 writes an
incomplete receipt with a result for each output. Exit 2 means the run or
receipt could not be completed.
The verifier creates receipt files exclusively at mode `0600`. File each
receipt with the exact plan and link it from the existing private
delivery record. Rerun with a new receipt once the destination is observable.
Keep live evidence out of public CI and the public repository.

For a release already cleared under an earlier revision, run the read-only
check from the separate verifier checkout immediately after the release goes
public and again after content delivery. Use the originally cleared product
commit and approved content edition in the plan. This does not rebuild or
change the approved tag.
