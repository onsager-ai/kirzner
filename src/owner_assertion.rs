//! Verify original user-verified WebAuthn assertions against independently pinned trust.
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub(crate) struct InvalidAssertion;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Assertion {
    authenticator_data: String,
    client_data_json: String,
    credential_id: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebAuthnConfig {
    algorithm: String,
    credential_id: String,
    origin: String,
    public_key_pem: String,
    rp_id: String,
}

pub(crate) struct OwnerKey {
    credential_id: Vec<u8>,
    public_key: UnparsedPublicKey<Vec<u8>>,
    origin: String,
    rp_id_hash: [u8; 32],
}

impl OwnerKey {
    pub(crate) fn new(config: WebAuthnConfig) -> Result<Self, InvalidAssertion> {
        if config.algorithm != "ES256" || config.origin.is_empty() || config.rp_id.is_empty() {
            return Err(InvalidAssertion);
        }
        let credential_id = decode(&config.credential_id)?;
        let mut lines = config.public_key_pem.lines();
        if lines.next() != Some("-----BEGIN PUBLIC KEY-----")
            || lines.next_back() != Some("-----END PUBLIC KEY-----")
        {
            return Err(InvalidAssertion);
        }
        let der = STANDARD
            .decode(lines.collect::<String>())
            .map_err(|_| InvalidAssertion)?;
        // SubjectPublicKeyInfo for id-ecPublicKey / prime256v1 with a 65-byte SEC1 point.
        const P256_SPKI: &[u8] = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\xce\x3d\x03\x01\x07\x03\x42\x00";
        let point = der
            .strip_prefix(P256_SPKI)
            .filter(|point| point.len() == 65 && point[0] == 4)
            .ok_or(InvalidAssertion)?;
        Ok(Self {
            credential_id,
            public_key: UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point.to_vec()),
            origin: config.origin,
            rp_id_hash: Sha256::digest(config.rp_id.as_bytes()).into(),
        })
    }

    pub(crate) fn verify(
        &self,
        assertion: &Assertion,
        approval: &impl Serialize,
    ) -> Result<(), InvalidAssertion> {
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

        let credential_id = decode(&assertion.credential_id)?;
        let raw_client = decode(&assertion.client_data_json)?;
        let mut authenticator = decode(&assertion.authenticator_data)?;
        let signature = decode(&assertion.signature)?;
        let client: ClientData =
            serde_json::from_slice(&raw_client).map_err(|_| InvalidAssertion)?;
        let challenge = URL_SAFE_NO_PAD.encode(challenge(approval)?);
        if credential_id != self.credential_id
            || client.kind != "webauthn.get"
            || client.challenge != challenge
            || client.origin != self.origin
            || client.cross_origin
            || client.top_origin.is_some()
        {
            return Err(InvalidAssertion);
        }
        let auth_len = authenticator.len();
        authenticator.extend_from_slice(&Sha256::digest(&raw_client));
        self.public_key
            .verify(&authenticator, &signature)
            .map_err(|_| InvalidAssertion)?;
        let auth_data = &authenticator[..auth_len];
        if auth_data.len() < 37
            || auth_data[..32] != self.rp_id_hash
            || auth_data[32] & 0x05 != 0x05
            || auth_data[32] & 0x40 != 0
            || (auth_data[32] & 0x80 == 0) != (auth_data.len() == 37)
        {
            return Err(InvalidAssertion);
        }
        Ok(())
    }
}

pub(crate) fn challenge(approval: &impl Serialize) -> Result<[u8; 32], InvalidAssertion> {
    Ok(Sha256::digest(canonical(approval)?).into())
}

pub(crate) fn decode(value: &str) -> Result<Vec<u8>, InvalidAssertion> {
    // The no-pad engine also rejects non-zero trailing bits.
    if value.is_empty() {
        return Err(InvalidAssertion);
    }
    URL_SAFE_NO_PAD.decode(value).map_err(|_| InvalidAssertion)
}

pub(crate) fn canonical(value: &impl Serialize) -> Result<Vec<u8>, InvalidAssertion> {
    // Approval scopes use fixed ASCII keys, strings and safe integers.
    // Serializing via Value sorts its keys and emits the required escaping and decimal form.
    let sorted = serde_json::to_value(value).map_err(|_| InvalidAssertion)?;
    serde_json::to_vec(&sorted).map_err(|_| InvalidAssertion)
}
