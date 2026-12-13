# Publish a blog article on DEV

Use this flow for one personal DEV article with an exact canonical URL under
`https://marvinzhang.dev/blog/` or `https://www.marvinzhang.dev/blog/`.
Prepare the UTF-8 Markdown body, title, numeric
DEV account ID, local article version and up to four distinct lowercase
alphanumeric tags. Review the Markdown as it will appear on DEV. Kirzner sends
the original bytes and rejects a leading `---` delimiter, including after a BOM or
whitespace. Forem can read inline YAML after that delimiter and override JSON
fields such as visibility, title, canonical URL, tags and disclosure.
[Forem article model](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/models/article.rb#L1738) · [Pinned YAML parser](https://github.com/waiting-for-dev/front_matter_parser/tree/09a839ab9c04237df203af22c1c84f2a45a10ab6)

Choose disclosure explicitly for each article.

- `none` is for an article written without AI assistance. Kirzner sends Forem's
  `no_ai` enum, which produces no AI badge on the article. Keep the authored body
  unchanged. Forem's default `not_disclosed` represents an unanswered choice.
- `some_ai` is for human-authored work that used meaningful AI assistance. Add
  a short visible sentence to the original Markdown before review, such as
  “I wrote this article and used AI to help edit it.” Say what accurately describes
  the work and keep the sentence in the approved version. DEV uses `fully_autonomous`
  for primarily AI-generated writing. This flow excludes that category and
  AI-assisted promotional posts.
  [DEV disclosure and community guidance](https://dev.to/llms.txt) · [Forem enum and badge predicate](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/models/concerns/ai_disclosable.rb)

## Review once and deliver at the approved time

This example uses synthetic values. Preview runs offline and shows both exact
requests, the DEV destination and account, the article version, explicit
disclosure, the Kirzner-only writer policy and the UTC dispatch window.
The approval covers one unpublished draft creation and publication of the
same version via its verified creation ID. It authorizes no replies.

```sh
kirzner publish preview-dev-delivery --account-id 12345 --version 7 \
  --canonical-url https://www.marvinzhang.dev/blog/synthetic-example \
  --title 'A synthetic example' --markdown article-body.md \
  --tags rust,opensource --disclosure none \
  --dispatch-at 2031-05-07T08:00:00Z
```

After the owner approves the preview, invoke the following command at the
reviewed UTC time with that preview's `approval_sha256`. Keep the reviewed
input file and flags pinned for the executor.

```sh
kirzner publish deliver-dev --account-id 12345 --version 7 \
  --canonical-url https://www.marvinzhang.dev/blog/synthetic-example \
  --title 'A synthetic example' --markdown article-body.md \
  --tags rust,opensource --disclosure none \
  --dispatch-at 2031-05-07T08:00:00Z --writer-policy kirzner-only \
  --credential <id> --approval-hash <approved-sha256>
```

An external scheduler can invoke the same command. The executor must take the
digest from an explicit owner approval. The digest identifies the reviewed
request. The executor owns scheduling and authenticates the owner approval
through its own approval interface.

Both write requests must start at or after the reviewed time and before the
two-hour window ends. Verification and any immediate rollback can finish
after the window. A changed payload, version, account, canonical URL or
dispatch time requires a fresh review and approval. An existing claim on the
same account and canonical URL holds the article, including a claim from
the draft-only flow.

Kirzner checks the credential against the approved DEV account, then reserves
creation before sending the draft. It can resume within the window when it
has saved the exact creation receipt and can still verify the draft is
unpublished. It checks the account and current unpublished fields again
before reserving and sending publication. If the last local deadline check
stops a write before it is sent, Kirzner releases that write's claim. A fresh
approval can then create the draft if creation never started, or publish the
same confirmed scheduled draft if its approved article fields and version are
unchanged. An ambiguous write stays held. Check DEV before taking further
action on an uncertain result.

If the command's output was lost, rerun `deliver-dev` with the same reviewed
inputs and digest. After expiration, it reads the durable result from the
local workspace without opening the credential or contacting DEV. It
reports an unknown status for a claimed write whose result could not be
established. The command exits successfully only for a verified public result.

## Create an unpublished draft only

The examples use synthetic values. Preview runs offline and includes the exact
proposed JSON, destination, account, version and explicit disclosure choice.

```sh
kirzner publish preview-dev-draft --account-id 12345 --version 7 \
  --canonical-url https://marvinzhang.dev/blog/synthetic-example \
  --title 'A synthetic example' --markdown article-body.md \
  --tags rust,opensource --disclosure none
```

After review, authorize creation by changing the subcommand to
`create-dev-draft` and adding `--credential <id> --approval-hash <review_sha256>`.
Kirzner authenticates the stored key with `GET /api/users/me` before making a
durable claim for the account and canonical URL. It sends one `POST /api/articles`
with `published: false`. After an exact creation response proves the draft ID,
owner, content and native disclosure, it checks the same ID and approved
fields in the signed-in user's unpublished list. The draft receipt describes
what Kirzner verified at that time. The list omits the disclosure enum, so the
receipt identifies disclosure **at creation**.
[DEV API](https://dev.to/api/v1/openapi.json) · [Forem create and list actions](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/controllers/concerns/api/articles_controller.rb#L150) · [Creation view](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/views/api/v1/articles/show.json.jbuilder) · [Draft-list view](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/views/api/v1/articles/me.json.jbuilder)

An uncertain attempt stays `unknown` and holds subsequent versions of that
account and canonical URL. Run `reconcile-dev-draft` with the same flags and
digest to check the exact saved ID. It only reads from DEV. If Kirzner lost the
creation response or received one without the expected native enum, available
list data cannot establish that receipt. Review DEV yourself before taking
further action. The API's draft list is paginated and Kirzner checks its first
page. A missing result always requires operator review.

## Publish a previously reviewed standalone draft

Standalone drafts have their own creation approval. To publish an existing
standalone draft, review that draft and approve its public update using the
commands below. Scheduled delivery approvals use only the draft created under
the same approval.

```sh
kirzner publish preview-dev-publication --draft-id 67890 --account-id 12345 \
  --version 7 --canonical-url https://marvinzhang.dev/blog/synthetic-example \
  --title 'A synthetic example' --markdown article-body.md \
  --tags rust,opensource --disclosure none
```

For publication, change the subcommand to `publish-dev-draft` and add
`--credential <id> --approval-hash <approval_sha256> --writer-policy kirzner-only`.
The digest covers the exact public request, version, draft ID, account, origin
and disclosure.

## Verification and rollback

For either publication route, edit the draft only through Kirzner. Leave the
DEV editor and other integrations untouched. DEV exposes no draft revision
precondition. Before the update, Kirzner compares the authenticated draft
with the review and prints differing fields if it detects a change. When DEV
omits the draft's native disclosure, Kirzner uses the matching creation receipt
and sends the explicitly approved enum in the same `PUT` as the reviewed fields.
Kirzner verifies the ID, account, canonical URL, Markdown, title, tags and enum
through the public API. Tags must match exactly. A tag alias returned by DEV
appears as a difference. An uncertain publication is held and never resent.
[Forem public lookup and updater](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/controllers/concerns/api/articles_controller.rb#L114)

If the verified public article differs, Kirzner alerts the operator on stderr
and immediately asks Forem to set `published: false` on the same article using the
author update endpoint. Before recording the outcome, it checks the authenticated
unpublished list and an anonymous by-ID 404. If it can verify a simple DEV article
URL, it also requires an anonymous 404 when requesting that page as HTML. The
rollback preserves the current content. Forem reprocesses stored
Markdown, so a concurrent edit introducing YAML can override the rollback.
A failed or unverifiable rollback requires immediate operator action. Cached
copies and notifications may already have reached readers.
[Forem author update policy](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/app/policies/article_policy.rb#L68) · [Upstream unpublish tests](https://github.com/forem/forem/blob/3e573ce76a5a3f3dd42b7b5b2420ee66c36c78fc/spec/services/articles/updater_spec.rb#L248)

## Install or rotate the owner key

Once live setup is authorized, generate a key in **Settings → Extensions →
DEV API Keys**. From the local owner account, pass it on private stdin to
`kirzner credentials import-dev-key`. Use a password
manager's piped output or redirect a privately owned `0600` file and remove the
temporary file after import. Keep the key out of arguments, environment
variables, logs and article files.

Kirzner gets the numeric account ID and username from one authenticated request
to `https://dev.to/api/users/me`. It saves both with the key in the existing
encrypted credential store and prints the verified username on success. Use
`kirzner credentials list` to find the stored credential ID for publishing.
If you already know the DEV username, add `--expected-username <name>`.
The username must match exactly, including case, before Kirzner opens the
workspace. On mismatch the command reports a generic credential target error.
If you already know the numeric account ID, add `--account-id <approved-id>`
to reject a key for a different account and get the credential metadata JSON
on success.

Reimport a key for the same numeric account to rotate it in place, then
revoke the old key in DEV. On retirement revoke both the DEV key and the stored
credential. The client uses fixed HTTPS DEV endpoints without redirects or
retries.
[DEV key settings](https://dev.to/settings/extensions) · [Kirzner key files](self-hosting.md#credential-key-files)

## Manual fallback

If the connector is gated for the release slot, hand the approved Markdown,
title, tags, canonical URL and native disclosure choice to the owner or
designated publisher for paste and review in the DEV editor. Check for an
existing draft or public article first if Kirzner recorded an uncertain effect.
Check the final article and native disclosure in DEV before recording it as
published. Connector behavior here is pinned to upstream source and synthetic
fixtures. Authenticated DEV behavior still needs owner-authorized verification.
