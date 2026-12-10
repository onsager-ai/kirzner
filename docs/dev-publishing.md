# DEV article draft preview

Prepare one human-authored English Markdown article that used meaningful AI
assistance. Supply the Markdown body without YAML front matter, the title,
the exact original English blog URL, the DEV account's numeric ID, and the
local article version under review. Omit `--tags` for zero tags or pass up to
four distinct lowercase alphanumeric DEV tag names. This example uses
synthetic IDs and content.

```sh
kirzner publish preview-dev-draft --account-id 12345 --version 7 \
  --canonical-url https://marvinzhang.dev/blog/synthetic-example \
  --title 'A synthetic example' --markdown article-body.md --tags rust,opensource
```

The preview contains the complete proposed request, including `published: false`
and `ai_disclosure_level: "some_ai"`. Its digest covers the request, account ID,
and supplied version. The command leaves the workspace and the remote account
untouched. Record actual approval and remote evidence separately when a live
connector is available. Review the actual authorship before selecting this flow.
DEV uses `fully_autonomous` for primarily AI-produced content, even when a human
reviewed or approved it. [DEV AI disclosure guidance](https://dev.to/llms.txt)

## API evidence and decision

- DEV documents `POST /api/articles` for creation and
  `PUT /api/articles/{id}` for updating the exact existing article. Both accept
  the nested `article.ai_disclosure_level` field. DEV's public article API
  returned `some_ai` with label `AI-assisted` for article `5218398`, confirming
  the deployed public representation. In Forem source, the v1 controller
  validates the field and permits it when the instance enables AI disclosure.
  Front matter can override article fields, including `published`.
  [DEV OpenAPI](https://dev.to/api/v1/openapi.json) · [Public article response](https://dev.to/api/articles/5218398) · [Forem controller](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/controllers/concerns/api/articles_controller.rb#L826) · [Forem front matter](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/models/article.rb#L1805)
- `GET /api/users/me` authenticates the key and returns the numeric account ID.
  `GET /api/articles/me/unpublished` lists that user's unpublished records.
  Its OpenAPI schema reuses `ArticleIndex`, which lists the disclosure fields,
  but upstream v1 draft-list serialization omits them in both the native path
  and Jbuilder. By-ID `GET /api/articles/{id}` retrieves published records only.
  The creation response can report the accepted disclosure at creation time.
  A later read must establish the **current** disclosure on the persisted draft
  before Kirzner uses publish approval. An article preview renders submitted
  Markdown without reading an existing draft. Authenticated DEV draft read-back
  remains unverified.
  [DEV OpenAPI](https://dev.to/api/v1/openapi.json) · [Forem draft-list code](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/controllers/concerns/api/articles_controller.rb#L55) · [Forem draft-list view](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/views/api/v1/articles/me.json.jbuilder)
- DEV documents no revision precondition or conditional update on the article
  `PUT`. A matching read immediately before `PUT` still leaves a window for
  concurrent edits. A visibility-only update could publish intervening edits.
  Sending the reviewed bytes with the update could overwrite them. A local
  lock covers Kirzner's own writes only, and read-back after the write cannot
  protect against either effect. [DEV OpenAPI](https://dev.to/api/v1/openapi.json) · [Forem updater](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/services/articles/updater.rb)

Keep the DEV CLI offline until the authenticated API can verify current draft
metadata including disclosure, and the owner has decided how to handle concurrent
edits. An owner-operated final publish in the DEV editor would be a separate
scope decision. For API publishing, reserve writes in the existing request
ledger. A draft-create intent that might already have reached DEV must hold
replacements for the same account and canonical article. A publish intent must
hold further writes to the same draft. Keep uncertain outcomes as `Unknown`
until authenticated evidence confirms the saved draft or the exact approved
public article. The publication approval must be separate from draft creation
and current for that account, origin, remote draft ID, version, bytes, canonical
URL and disclosure. Reconciliation reads must never send a replacement write.

## Credential setup after the live connector is enabled

The owner can generate an API key under **Settings → Extensions → DEV API Keys**
once live setup is separately authorized. The future DEV credential option should
use the existing owner-only **Settings → Credentials** masked input and encrypted
store. Bind the key to `https://dev.to` and verify it with authenticated
`GET /api/users/me` over that origin, comparing the numeric ID with the approved
owner account before storing the credential or permitting any article request.
The same read-only check verifies the configured account without publishing.
For rotation, generate a replacement upstream, use **Replace** in the owner
credential form, verify it against the same ID, then revoke the old key in DEV.
Revoke the upstream key and the stored credential when retiring the connector.
The current preview accepts no key. Keep keys out of command arguments,
environment variables, logs and article files.
[DEV key settings](https://dev.to/settings/extensions) · [Kirzner credential store](credentials.md)

The offline slice is roughly 1–2 engineering hours. Estimate 6–10 further hours
for the encrypted provider, two approval and ledger transitions, reconciliation,
and GitHub-hosted fixture coverage once the API and concurrency decisions are
settled. That estimate excludes vendor changes and owner-authorized live acceptance.
