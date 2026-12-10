//! Synthetic approval contract. The native host has no trusted CSDN producer
//! or account verifier wired to it.
use crate::owner_assertion::{Assertion, OwnerKey, challenge};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ORIGIN: &str = "https://editor.csdn.net";
const DESTINATION: &str = "https://editor.csdn.net/md/";
const EXPIRY: u64 = 1_893_456_000;

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct EditorScope {
    attempt_id: String,
    proposal_version: u32,
    review_hash: String,
    origin: String,
    destination: String,
    account_id: String,
    package_digest: String,
    asset_digests: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FillApproval {
    action: FillAction,
    scope: EditorScope,
    expires_at: u64,
    request_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
enum FillAction {
    #[serde(rename = "csdn.fill")]
    Fill,
}

impl FillApproval {
    fn verifies_binding(
        &self,
        owner_key: &OwnerKey,
        assertion: &Assertion,
        saved_scope: &EditorScope,
        now: u64,
    ) -> bool {
        owner_key.verify(assertion, self).is_ok()
            && now < self.expires_at
            && self.scope.origin == ORIGIN
            && self.scope.destination == DESTINATION
            && &self.scope == saved_scope
    }
}

fn fill_approval() -> FillApproval {
    FillApproval {
        action: FillAction::Fill,
        scope: EditorScope {
            attempt_id: "attempt-01".into(),
            proposal_version: 1,
            review_hash: "1".repeat(64),
            origin: ORIGIN.into(),
            destination: DESTINATION.into(),
            account_id: "synthetic-account".into(),
            package_digest: "2".repeat(64),
            asset_digests: vec!["3".repeat(64), "4".repeat(64)],
        },
        expires_at: EXPIRY,
        request_id: "fixture-fill-001".into(),
    }
}

fn synthetic_assertion(
    scope: &impl Serialize,
    rng: &SystemRandom,
    key: &EcdsaKeyPair,
) -> Assertion {
    let client_data = serde_json::to_vec(&json!({
        "type": "webauthn.get",
        "challenge": URL_SAFE_NO_PAD.encode(challenge(scope).unwrap()),
        "origin": "https://approval.example.invalid",
    }))
    .unwrap();
    let mut authenticator_data = Sha256::digest(b"approval.example.invalid").to_vec();
    authenticator_data.extend_from_slice(&[0x05, 0, 0, 0, 0]);
    let signed = [&authenticator_data[..], &Sha256::digest(&client_data)[..]].concat();
    serde_json::from_value(json!({
        "authenticator_data": URL_SAFE_NO_PAD.encode(authenticator_data),
        "client_data_json": URL_SAFE_NO_PAD.encode(client_data),
        "credential_id": URL_SAFE_NO_PAD.encode(b"synthetic-owner"),
        "signature": URL_SAFE_NO_PAD.encode(key.sign(rng, &signed).unwrap()),
    }))
    .unwrap()
}

#[test]
fn csdn_assertion_binds_every_field_and_only_the_current_scope() {
    let rng = SystemRandom::new();
    let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
    let signing_key = EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref(), &rng).unwrap();
    let spki_prefix = b"\x30\x59\x30\x13\x06\x07\x2a\x86\x48\xce\x3d\x02\x01\x06\x08\x2a\x86\x48\xce\x3d\x03\x01\x07\x03\x42\x00";
    let spki = [spki_prefix.as_slice(), signing_key.public_key().as_ref()].concat();
    let key = OwnerKey::new(
        serde_json::from_value(json!({
            "algorithm": "ES256",
            "credential_id": URL_SAFE_NO_PAD.encode(b"synthetic-owner"),
            "origin": "https://approval.example.invalid",
            "public_key_pem": format!("-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----", STANDARD.encode(spki)),
            "rp_id": "approval.example.invalid",
        }))
        .unwrap(),
    )
    .unwrap();

    let fill = fill_approval();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(challenge(&fill).unwrap()),
        "Xt-ZtgYrimxDhs-KmefCvdyhaYWbOJ8Zqus65M8NYUs"
    );
    let assertion = synthetic_assertion(&fill, &rng, &signing_key);
    assert!(fill.verifies_binding(&key, &assertion, &fill.scope, EXPIRY - 1));
    assert!(!fill.verifies_binding(&key, &assertion, &fill.scope, EXPIRY));
    let original = serde_json::to_value(&fill).unwrap();
    for (path, replacement) in [
        ("/scope/attempt_id", json!("attempt-02")),
        ("/scope/proposal_version", json!(2)),
        ("/scope/review_hash", json!("a".repeat(64))),
        ("/scope/origin", json!("https://other.example.invalid")),
        ("/scope/destination", json!("https://editor.csdn.net/md/2")),
        ("/scope/account_id", json!("other-synthetic-account")),
        ("/scope/package_digest", json!("b".repeat(64))),
        (
            "/scope/asset_digests",
            json!(["4".repeat(64), "3".repeat(64)]),
        ),
        ("/expires_at", json!(EXPIRY + 1)),
        ("/request_id", json!("fixture-fill-002")),
    ] {
        let mut mutated = original.clone();
        *mutated.pointer_mut(path).unwrap() = replacement;
        let changed: FillApproval = serde_json::from_value(mutated).unwrap();
        assert!(
            !changed.verifies_binding(&key, &assertion, &changed.scope, EXPIRY - 1),
            "{path}"
        );
        if path.starts_with("/scope/") {
            assert!(
                !fill.verifies_binding(&key, &assertion, &changed.scope, EXPIRY - 1),
                "{path}"
            );
        }
    }

    let mut swapped_action = original;
    swapped_action["action"] = json!("x.article.draft_and_publish");
    assert!(serde_json::from_value::<FillApproval>(swapped_action).is_err());

    // Even with the same signing key and RP, the two operations verify
    // against different challenges.
    let x_fixture: Value =
        serde_json::from_str(include_str!("../tests/fixtures/x-article-approval.json")).unwrap();
    let x_scope = &x_fixture["handoff"]["approval"];
    assert!(x_scope.is_object());
    assert!(key.verify(&assertion, x_scope).is_err());
    let x_assertion = synthetic_assertion(x_scope, &rng, &signing_key);
    assert!(key.verify(&x_assertion, x_scope).is_ok());
    assert!(!fill.verifies_binding(&key, &x_assertion, &fill.scope, EXPIRY - 1));
}
