use super::Error;
use crate::{
    credentials::crypto,
    owner_assertion::{Assertion, OwnerKey, canonical, decode},
    x::articles::article_hash,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Handoff {
    pub(super) approval: Approval,
    assertion: Assertion,
    draft_body: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Approval {
    action: String,
    article_sha256: String,
    body_sha256: String,
    pub(super) destination: Destination,
    pub(super) expires_at: u64,
    pub(super) request_id: String,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Destination {
    pub(super) account: String,
    pub(super) api_base: String,
    channel: String,
    pub(super) credential_id: String,
}

impl Handoff {
    pub(super) fn parse(bytes: &[u8], filename_id: &str) -> Result<Self, Error> {
        let handoff: Self = serde_json::from_slice(bytes).map_err(|_| Error::ApprovalInvalid)?;
        let approval = &handoff.approval;
        if canonical(&handoff).map_err(|_| Error::ApprovalInvalid)? != bytes
            || !valid_request_id(&approval.request_id)
            || approval.request_id != filename_id
            || approval.action != "x.article.draft_and_publish"
            || !(1..=9_007_199_254_740_991).contains(&approval.expires_at)
            || !valid_digest(&approval.body_sha256)
            || !valid_digest(&approval.article_sha256)
            || !approval.destination.valid()
        {
            return Err(Error::ApprovalInvalid);
        }
        Ok(handoff)
    }

    pub(super) fn verify(&self, key: &OwnerKey) -> Result<Vec<u8>, Error> {
        let draft = decode(&self.draft_body).map_err(|_| Error::ApprovalInvalid)?;
        key.verify(&self.assertion, &self.approval)
            .map_err(|_| Error::ApprovalInvalid)?;
        Ok(draft)
    }
}

impl Approval {
    pub(super) fn binds(&self, body: &[u8], destination: &Destination) -> bool {
        self.body_sha256 == format!("{:x}", Sha256::digest(body))
            && self.article_sha256
                == article_hash(
                    &self.destination.api_base,
                    &self.destination.credential_id,
                    body,
                )
            && self.destination == *destination
    }
}

impl Destination {
    pub(super) fn valid(&self) -> bool {
        self.account
            .as_bytes()
            .first()
            .is_some_and(|byte| matches!(byte, b'1'..=b'9'))
            && self.account.bytes().all(|byte| byte.is_ascii_digit())
            && self.channel == "x"
            && url::Url::parse(&self.api_base).is_ok_and(|url| url.has_host())
            && crypto::valid_id(&self.credential_id)
    }
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(super) fn valid_request_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(super) fn check_draft(body: &[u8]) -> Result<(), Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Draft {
        title: String,
        content_state: Content,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Content {
        blocks: Vec<Value>,
        #[serde(rename = "entities")]
        _entities: Vec<Value>,
    }
    let draft: Draft = serde_json::from_slice(body).map_err(|_| Error::ApprovalInvalid)?;
    if draft.title.trim().is_empty() || draft.content_state.blocks.is_empty() {
        return Err(Error::ApprovalInvalid);
    }
    Ok(())
}
