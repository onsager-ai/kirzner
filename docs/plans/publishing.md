# Publishing decision sequence

This plan records the current acceptance state and gates for publishing work. Kirzner owns the publishing product and supervised-browser fallback; Ogilvy owns campaign content and channel plans. A prepared or verified draft is not a public post. The supervised lifecycle and its evidence meanings are defined in [supervised-publishing.md](../supervised-publishing.md).

## Phase 0 — keyfile hardening

**Accepted.** Merged in [PR #311](https://github.com/onsager-ai/kirzner/pull/311) (`c249cbe2`). No further acceptance is implied for later phases.

## Phase 1A — X Premium limits and media scope

**Accepted.** Merged in [PR #310](https://github.com/onsager-ai/kirzner/pull/310) (`888bc765`). The scope decision is not evidence of live X posting.

## Phase 1C — Article adapter

**Code accepted; verification is synthetic only.** Merged in [PR #312](https://github.com/onsager-ai/kirzner/pull/312) (`82675c69`). Do not describe it as live-verified.

## Phase 1B — signed, coverless X Article

**Implementation accepted with mock evidence; live acceptance pending.** Merged in [PR #313](https://github.com/onsager-ai/kirzner/pull/313) (`fbc7c402`). The first Article is coverless. Under decisions 3276 and 3338, the isolated publisher must verify the original owner-verified passkey assertion for the exact content hash and destination against trusted owner keys, and enforce one-time approval, before publishing. The installer must be fixed and run by the owner after a distinct owner phone approval. A covered approval must never be converted into a coverless post. Any later cover support must prove a trusted binding between the approved image bytes and the provider media ID.

Under decision 3369, reject every supplied cover field before making a claim or writing to X. Preserve covered-content rejection and the future requirement for a trusted bytes-to-provider-ID binding.

Live acceptance requires every gate below:

1. Review the unit and fixed installer.
2. Establish a trusted approval producer that creates the original owner-verified passkey assertion.
3. Obtain a distinct owner phone approval, then have the owner run the fixed installer.
4. Verify the assertion against trusted owner keys, bound to the exact content hash and destination, and enforce one-time approval.
5. Set up the scoped X app, callback, credit, and OAuth flow.
6. Obtain a fresh access token.
7. Obtain separate owner approval for the exact live X acceptance.
8. Keep the operation bound to the approved content and coverless Article; stop on any mismatch or ambiguous outcome.

No single gate substitutes for another. Until all are met, report only mock verification.

## Phase 2B — personal, unverified WeChat OA

**Fixture acceptance is synthetic only.** Merged in [PR #315](https://github.com/onsager-ai/kirzner/pull/315) (`3d15000ca7bc35dcce295dccca64e9b9c6b8f337`). The fixture covers a WeChat-compatible styled paste, an explicit **Save Draft**, and matching read-back from Draft Box. An `Unknown` result requires reconciliation before continuing. These synthetic fixtures do not establish live editor behavior or publication.

A live URL receipt is optional and separately gated. Any live step requires its own authorization, including desktop access, login/QR interaction, credentials, and installs. No WeChat API integration or allowlist is in scope. Keep final publication an operator action; record a live URL only as operator-supplied evidence. The fixture approval does not authorize any live step.

## Phase 3 — later work

**Not yet scoped or accepted.** Start only from a specific brief with acceptance evidence and gates. Do not infer requirements, deadlines, fees, or permission to post from this sequence.

## Shared acceptance rules

- Preserve proposal versions, approval decisions, package attempts, and lifecycle evidence. Current transitions require approval of the current proposal version; ambiguity becomes `unknown` and requires operator reconciliation before continuing.
- `prepared_in_editor` does not prove persistence. `verified_draft` requires matching read-back and a remote draft identifier. `confirmed_public` requires a separate operator action and explicit live HTTPS URL; Kirzner does not independently verify remote publication.
- Any X spend must remain within an owner-approved spend limit. This plan does not add work, set deadlines, authorize fees, or authorize posts.
