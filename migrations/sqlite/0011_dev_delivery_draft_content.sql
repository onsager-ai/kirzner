-- Preserve the original approval and bind new scheduled creation receipts to
-- the exact draft version independently of its dispatch window.
ALTER TABLE dev_draft_claims ADD COLUMN delivery_content_sha256 TEXT;

-- A fresh publication approval can use a draft created under an earlier one.
ALTER TABLE dev_publication_claims ADD COLUMN draft_approval_sha256 TEXT;
