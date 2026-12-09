# Publishing decision sequence

This plan records the current acceptance state and gates for publishing work. Kirzner owns the publishing product and supervised-browser fallback; Ogilvy owns campaign content and channel plans. A prepared or verified draft is not a public post. The supervised lifecycle and its evidence meanings are defined in [supervised-publishing.md](../supervised-publishing.md).

## Phase 0 — keyfile hardening

**Accepted.** Merged in [PR #311](https://github.com/onsager-ai/kirzner/pull/311) (`c249cbe2`). No further acceptance is implied for later phases.

## Phase 1A — X Premium limits and media scope

**Accepted.** Merged in [PR #310](https://github.com/onsager-ai/kirzner/pull/310) (`888bc765`). The scope decision is not evidence of live X posting.

## Phase 1C — Article adapter

**Code accepted; verification is synthetic only.** Merged in [PR #312](https://github.com/onsager-ai/kirzner/pull/312) (`82675c69`). Do not describe it as live-verified.

## Phase 1B — signed, coverless X Article

**Implementation accepted with mock evidence; live acceptance pending.** Merged in [PR #313](https://github.com/onsager-ai/kirzner/pull/313) (`fbc7c402`). The first Article is coverless. A covered approval must never be converted into a coverless post. Any later cover support must prove a trusted binding between the approved image bytes and the provider media ID.

Live acceptance requires every gate below:

1. Review the unit and installer.
2. Establish a trusted approval producer.
3. Obtain owner authorization to install it.
4. Set up the scoped X app, callback, credit, and OAuth flow.
5. Obtain a fresh access token.
6. Obtain owner approval for the exact live X acceptance.
7. Keep the operation bound to the approved content and coverless Article; stop on any mismatch or ambiguous outcome.

No single gate substitutes for another. Until all are met, report only mock verification.

## Phase 2B — personal, unverified WeChat OA

**Preparatory work is approved in parallel; acceptance is fixture-only.** Reuse the existing supervised lifecycle. Fixture acceptance requires WeChat-compatible styled HTML, an explicit **Save Draft**, and read-back verification. Label all fixture evidence synthetic; it does not establish live editor behavior or publication.

A live URL receipt is optional and separately gated. Any live step requires its own authorization, including desktop access, login/QR interaction, credentials, and installs. No WeChat API integration or allowlist is in scope. Keep final publication an operator action; record a live URL only as operator-supplied evidence.

## Phase 3 — later work

**Not yet scoped or accepted.** Start only from a specific brief with acceptance evidence and gates. Do not infer requirements, deadlines, fees, or permission to post from this sequence.

## Shared acceptance rules

- Preserve proposal versions, approval decisions, package attempts, and lifecycle evidence. Current transitions require approval of the current proposal version; ambiguity becomes `unknown` and requires operator reconciliation before continuing.
- `prepared_in_editor` does not prove persistence. `verified_draft` requires matching read-back and a remote draft identifier. `confirmed_public` requires a separate operator action and explicit live HTTPS URL; Kirzner does not independently verify remote publication.
- Any X spend must remain within an owner-approved spend limit. This plan does not add work, set deadlines, authorize fees, or authorize posts.
