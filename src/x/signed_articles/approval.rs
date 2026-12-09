use super::Error;
use crate::{credentials::crypto, x::articles::article_hash};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Assertion {
    authenticator_data: String,
    client_data_json: String,
    credential_id: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WebAuthnConfig {
    algorithm: String,
    credential_id: String,
    origin: String,
    public_key_pem: String,
    rp_id: String,
}

pub(super) struct OwnerKey {
    credential_id: Vec<u8>,
    public_key: UnparsedPublicKey<Vec<u8>>,
    origin: String,
    rp_id_hash: [u8; 32],
}

impl OwnerKey {
    pub(super) fn new(config: WebAuthnConfig) -> Result<Self, Error> {
        if config.algorithm != "ES256" || config.origin.is_empty() || config.rp_id.is_empty() {
            return Err(Error::PublishFailed);
        }
        let credential_id = decode(&config.credential_id).map_err(|_| Error::PublishFailed)?;
        let mut lines = config.public_key_pem.lines();
        if lines.next() != Some("-----BEGIN PUBLIC KEY-----")
            || lines.next_back() != Some("-----END PUBLIC KEY-----")
        {
            return Err(Error::PublishFailed);
        }
        let der = STANDARD
            .decode(lines.collect::<String>())
            .map_err(|_| Error::PublishFailed)?;
        // SubjectPublicKeyInfo for id-ecPublicKey / prime256v1 with a 65-byte SEC1 point.
        const P256_SPKI: &[u8] = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\xce\x3d\x03\x01\x07\x03\x42\x00";
        let point = der
            .strip_prefix(P256_SPKI)
            .filter(|point| point.len() == 65 && point[0] == 4)
            .ok_or(Error::PublishFailed)?;
        Ok(Self {
            credential_id,
            public_key: UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point.to_vec()),
            origin: config.origin,
            rp_id_hash: Sha256::digest(config.rp_id.as_bytes()).into(),
        })
    }
}

impl Handoff {
    pub(super) fn parse(bytes: &[u8], filename_id: &str) -> Result<Self, Error> {
        let handoff: Self = serde_json::from_slice(bytes).map_err(|_| Error::ApprovalInvalid)?;
        let approval = &handoff.approval;
        if canonical(&handoff)? != bytes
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
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ClientData {
            #[serde(rename = "type")]
            kind: String,
            challenge: String,
            origin: String,
            #[serde(default)]
            cross_origin: bool,
            #[serde(default)]
            top_origin: Option<String>,
        }

        let assertion = &self.assertion;
        let draft = decode(&self.draft_body)?;
        let credential_id = decode(&assertion.credential_id)?;
        let raw_client = decode(&assertion.client_data_json)?;
        let mut authenticator = decode(&assertion.authenticator_data)?;
        let signature = decode(&assertion.signature)?;
        let client: ClientData =
            serde_json::from_slice(&raw_client).map_err(|_| Error::ApprovalInvalid)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(canonical(&self.approval)?));
        if credential_id != key.credential_id
            || client.kind != "webauthn.get"
            || client.challenge != challenge
            || client.origin != key.origin
            || client.cross_origin
            || client.top_origin.is_some()
        {
            return Err(Error::ApprovalInvalid);
        }
        let auth_len = authenticator.len();
        authenticator.extend_from_slice(&Sha256::digest(&raw_client));
        key.public_key
            .verify(&authenticator, &signature)
            .map_err(|_| Error::ApprovalInvalid)?;
        let auth_data = &authenticator[..auth_len];
        if auth_data.len() < 37
            || auth_data[..32] != key.rp_id_hash
            || auth_data[32] & 0x05 != 0x05
            || auth_data[32] & 0x40 != 0
            || (auth_data[32] & 0x80 == 0) != (auth_data.len() == 37)
        {
            return Err(Error::ApprovalInvalid);
        }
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

fn decode(value: &str) -> Result<Vec<u8>, Error> {
    // The no-pad engine also rejects non-zero trailing bits.
    if value.is_empty() {
        return Err(Error::ApprovalInvalid);
    }
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| Error::ApprovalInvalid)
}

fn canonical(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    // The handoff schema uses only fixed ASCII keys, strings and safe integers.
    // Serializing via Value sorts its keys and emits the required escaping and decimal form.
    let sorted = serde_json::to_value(value).map_err(|_| Error::ApprovalInvalid)?;
    serde_json::to_vec(&sorted).map_err(|_| Error::ApprovalInvalid)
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
