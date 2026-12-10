-- A claim survives process failure and holds all later versions for this account
-- and canonical article. The ID is saved only from an exact creation response.
CREATE TABLE dev_draft_claims (
    account_id INTEGER NOT NULL CHECK (account_id > 0),
    canonical_url TEXT NOT NULL,
    review_sha256 TEXT NOT NULL,
    native_id INTEGER CHECK (native_id > 0),
    confirmed_at TEXT CHECK (confirmed_at IS NULL OR native_id IS NOT NULL),
    PRIMARY KEY (account_id, canonical_url)
);

CREATE TABLE dev_publication_claims (
    native_id INTEGER NOT NULL PRIMARY KEY CHECK (native_id > 0),
    account_id INTEGER NOT NULL CHECK (account_id > 0),
    approval_sha256 TEXT NOT NULL,
    outcome_json TEXT
);
