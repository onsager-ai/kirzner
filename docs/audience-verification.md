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
actual URLs are available. Verification is complete when the gate exits zero
with a new private receipt for that plan. Keep publication status and URLs in
the existing publishing and campaign records.

Open the pinned verifier checkout with Node 24, the locked frontend Playwright
dependency and Chromium. Set `CHROMIUM_PATH` if using a system Chromium.

```sh
node scripts/release-gate/verify-audience.mjs "$plan" "$receipt"
```

The corresponding Duhem VD is `qa/kirzner-audience.vd.yml`. Pass the absolute
paths as `checkout`, `plan` and `receipt` inputs. Use the pinned Duhem version
from the checks workflow and keep the Duhem database and report private.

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

For page outputs, `content` is an array of `selector` and `sha256` pairs for
visible elements. Derive each digest from approved rendered text first using
`textDigest` from `verify-audience.mjs` (Unicode NFC, collapsed whitespace).
Set `imageSelector` to select the complete ordered list of actual `<img>`
elements for the content and `images` to the matching list of `width`,
`height` and expected `url` or meaningful `alt` for each image. Use a scoped
`imageSelector` and `images: []` for text-only outputs. Expect dimensions and
source identities as delivered by the platform. When no stable image identity
is observable, keep the output unverified.

The verifier opens each destination in a clean browser session. Redirects,
login walls, unavailable outputs, stale revisions or text, and failed or
unexpected images prevent success. Exit 1 writes an incomplete receipt with a
result for each output. Exit 2 means the run or receipt could not be completed.
File each receipt with the exact plan and link it from the existing private
delivery record. Rerun with a new receipt once the destination is observable.
Keep live evidence out of public CI and the public repository.

For a release already cleared under an earlier revision, run the read-only
check from the separate verifier checkout immediately after the release goes
public and again after content delivery. Use the originally cleared product
commit and approved content edition in the plan. This does not rebuild or
change the approved tag.
