use super::*;
use std::{cell::RefCell, collections::VecDeque};

mod scheduled;

const ACCOUNT: i64 = 42;
const DRAFT: i64 = 83;
const TITLE: &str = "Synthetic article";
const CANONICAL: &str = "https://marvinzhang.dev/blog/synthetic";
const BODY: &str = "Exact synthetic Markdown.\r\n\r\n";
const TOKEN: &str = "synthetic-key";
const PUBLIC_API: &str = "https://dev.to/api/articles/83";
const PUBLIC_URL: &str = "https://dev.to/synthetic-author/synthetic-2a";

struct Expected {
    method: Method,
    endpoint: &'static str,
    payload: Option<Value>,
    reply: DevResult<(StatusCode, Value)>,
}

struct Fake(RefCell<VecDeque<Expected>>);

impl Fake {
    fn with(exchanges: impl IntoIterator<Item = Expected>) -> Self {
        Self(RefCell::new(exchanges.into_iter().collect()))
    }

    fn done(&self) {
        assert!(self.0.borrow().is_empty());
    }
}

impl Transport for Fake {
    async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)> {
        let expected = self
            .0
            .borrow_mut()
            .pop_front()
            .expect("unexpected DEV request");
        assert_eq!(request.method(), &expected.method);
        assert_eq!(request.url().as_str(), expected.endpoint);
        if expected.method == Method::GET && matches!(expected.endpoint, PUBLIC_API | PUBLIC_URL) {
            assert!(!request.headers().contains_key("api-key"));
            assert!(!request.headers().contains_key("authorization"));
        } else {
            assert_eq!(request.headers()["api-key"], TOKEN);
            assert!(request.headers()["api-key"].is_sensitive());
        }
        let accept = if expected.endpoint == PUBLIC_URL {
            "text/html"
        } else {
            "application/vnd.forem.api-v1+json"
        };
        assert_eq!(request.headers()["accept"], accept);
        let body = request
            .body()
            .map(|body| serde_json::from_slice::<Value>(body.as_bytes().unwrap()).unwrap());
        assert_eq!(body, expected.payload);
        expected.reply
    }
}

fn get(endpoint: &'static str, value: Value) -> Expected {
    Expected {
        method: Method::GET,
        endpoint,
        payload: None,
        reply: Ok((StatusCode::OK, value)),
    }
}

fn post(native_disclosure: &str, reply: DevResult<(StatusCode, Value)>) -> Expected {
    Expected {
        method: Method::POST,
        endpoint: ARTICLES,
        payload: Some(payload(native_disclosure, false)),
        reply,
    }
}

fn payload(native_disclosure: &str, published: bool) -> Value {
    json!({"article": {
        "title": TITLE,
        "body_markdown": BODY,
        "published": published,
        "canonical_url": CANONICAL,
        "tags": ["rust", "cli"],
        "ai_disclosure_level": native_disclosure
    }})
}

fn owner() -> Expected {
    get(ME, json!({"id": ACCOUNT}))
}

#[tokio::test]
async fn dev_key_import_rejects_invalid_identity_and_mismatch() {
    for document in [
        json!({"username": "synthetic-author"}),
        json!({"id": 0, "username": "synthetic-author"}),
        json!({"id": -1, "username": "synthetic-author"}),
        json!({"id": "42", "username": "synthetic-author"}),
        json!({"id": 42.0, "username": "synthetic-author"}),
        json!({"id": ACCOUNT}),
        json!({"id": ACCOUNT, "username": ""}),
        json!({"id": ACCOUNT, "username": "synthetic\nname"}),
        json!({"id": ACCOUNT, "username": TOKEN}),
    ] {
        let fake = Fake::with([get(ME, document)]);
        assert!(matches!(
            VerifiedDevKey::verify_with(&fake, TOKEN, None, None).await,
            Err(Error::ProviderUnavailable)
        ));
        fake.done();
    }

    let fake = Fake::with([get(
        ME,
        json!({"id": ACCOUNT, "username": "synthetic-author"}),
    )]);
    assert!(matches!(
        VerifiedDevKey::verify_with(&fake, TOKEN, Some(ACCOUNT + 1), Some("synthetic-author"))
            .await,
        Err(Error::Target)
    ));
    fake.done();

    let fake = Fake::with([get(
        ME,
        json!({"id": ACCOUNT, "username": "synthetic-author"}),
    )]);
    let result = VerifiedDevKey::verify_with(&fake, TOKEN, None, Some("Synthetic-author")).await;
    assert!(matches!(result, Err(Error::Target)));
    fake.done();

    let fake = Fake::with([]);
    assert!(matches!(
        VerifiedDevKey::verify_with(&fake, "synthetic\nkey", None, None).await,
        Err(Error::Invalid)
    ));
}

fn creation(native_disclosure: &str) -> Value {
    json!({
        "type_of": "article",
        "id": DRAFT,
        "user": {"user_id": ACCOUNT},
        "title": TITLE,
        "body_markdown": BODY,
        "canonical_url": CANONICAL,
        "tags": ["rust", "cli"],
        "tag_list": "rust, cli",
        "published_at": null,
        "ai_disclosure_level": native_disclosure
    })
}

fn unpublished() -> Value {
    json!({
        "type_of": "article",
        "id": DRAFT,
        "user": {"user_id": ACCOUNT},
        "title": TITLE,
        "body_markdown": BODY,
        "canonical_url": CANONICAL,
        "tag_list": ["rust", "cli"],
        "published": false,
        "published_at": null
    })
}

fn review(disclosure: DevDisclosure, version: u32) -> DevDraftReview<'static> {
    DevDraftReview::new(
        ACCOUNT,
        version,
        CANONICAL,
        TITLE,
        BODY,
        &["rust", "cli"],
        disclosure,
    )
    .unwrap()
}

fn digest(review: &DevDraftReview<'_>) -> String {
    review.preview().unwrap()["review_sha256"]
        .as_str()
        .unwrap()
        .into()
}

#[tokio::test]
async fn draft_write_uses_explicit_native_disclosure_and_confirms_private() {
    for (selected, native) in [
        (DevDisclosure::None, "no_ai"),
        (DevDisclosure::SomeAi, "some_ai"),
    ] {
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        let review = review(selected, 1);
        let digest = digest(&review);
        let fake = Fake::with([
            owner(),
            post(native, Ok((StatusCode::CREATED, creation(native)))),
            get(UNPUBLISHED, json!([unpublished()])),
        ]);
        let pool = business.dev_draft_pool();
        let outcome = execute(pool, &fake, TOKEN, &review, &digest, DevDraftMode::Create)
            .await
            .unwrap();
        fake.done();
        assert!(matches!(outcome, DevDraftOutcome::DraftCreated {
            draft_id: DRAFT, account_id: ACCOUNT, disclosure_at_creation, ..
        } if disclosure_at_creation == selected));
        assert_eq!(
            execute(pool, &fake, TOKEN, &review, &digest, DevDraftMode::Create).await,
            Ok(outcome)
        );
    }
}

#[tokio::test]
async fn wrong_owner_cannot_claim_or_create() {
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let review = review(DevDisclosure::None, 1);
    let fake = Fake::with([get(ME, json!({"id": ACCOUNT + 1}))]);
    let pool = business.dev_draft_pool();
    assert_eq!(
        execute(
            pool,
            &fake,
            TOKEN,
            &review,
            &digest(&review),
            DevDraftMode::Create
        )
        .await,
        Err(Error::Target)
    );
    fake.done();
    let claim_count: i64 = sqlx::query_scalar("SELECT count(*) FROM dev_draft_claims")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(claim_count, 0);
}

#[tokio::test]
async fn lost_create_response_holds_retry_and_replacement() {
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let original = review(DevDisclosure::None, 1);
    let replacement = review(DevDisclosure::SomeAi, 2);
    let fake = Fake::with([owner(), post("no_ai", Err(Error::ProviderUnavailable))]);
    let pool = business.dev_draft_pool();
    for mode in [
        DevDraftMode::Create,
        DevDraftMode::Create,
        DevDraftMode::Reconcile,
    ] {
        assert_eq!(
            execute(pool, &fake, TOKEN, &original, &digest(&original), mode).await,
            Err(Error::DevDraftUnknown)
        );
    }
    assert_eq!(
        execute(
            pool,
            &fake,
            TOKEN,
            &replacement,
            &digest(&replacement),
            DevDraftMode::Create
        )
        .await,
        Err(Error::DevDraftHeld)
    );
    fake.done();
}

#[tokio::test]
async fn a_compatible_create_receipt_can_be_reconciled_with_only_reads() {
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let review = review(DevDisclosure::SomeAi, 1);
    let digest = digest(&review);
    let mut mislabeled = unpublished();
    mislabeled["ai_disclosure_level"] = json!("no_ai");
    let fake = Fake::with([
        owner(),
        post("some_ai", Ok((StatusCode::CREATED, creation("some_ai")))),
        get(UNPUBLISHED, json!([mislabeled])),
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
    ]);
    let pool = business.dev_draft_pool();
    assert_eq!(
        execute(pool, &fake, TOKEN, &review, &digest, DevDraftMode::Create).await,
        Err(Error::DevDraftUnknown)
    );
    assert!(matches!(
        execute(
            pool,
            &fake,
            TOKEN,
            &review,
            &digest,
            DevDraftMode::Reconcile
        )
        .await,
        Ok(DevDraftOutcome::DraftCreated {
            draft_id: DRAFT,
            ..
        })
    ));
    fake.done();
}

#[tokio::test]
async fn draft_list_cannot_repair_a_missing_or_incorrect_creation_disclosure() {
    for (selected, native, received) in [
        (DevDisclosure::None, "no_ai", Some("some_ai")),
        (DevDisclosure::SomeAi, "some_ai", Some("no_ai")),
        (DevDisclosure::None, "no_ai", None),
    ] {
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        let review = review(selected, 1);
        let mut response = creation(received.unwrap_or(native));
        if received.is_none() {
            response
                .as_object_mut()
                .unwrap()
                .remove("ai_disclosure_level");
        }
        let fake = Fake::with([owner(), post(native, Ok((StatusCode::CREATED, response)))]);
        let digest = digest(&review);
        let pool = business.dev_draft_pool();
        for mode in [DevDraftMode::Create, DevDraftMode::Reconcile] {
            assert_eq!(
                execute(pool, &fake, TOKEN, &review, &digest, mode).await,
                Err(Error::DevDraftUnknown)
            );
        }
        fake.done();
    }
}

fn publish(native: &str, reply: DevResult<(StatusCode, Value)>) -> Expected {
    Expected {
        method: Method::PUT,
        endpoint: PUBLIC_API,
        payload: Some(payload(native, true)),
        reply,
    }
}

fn public_article(native: &str) -> Value {
    let mut article = creation(native);
    article["published_at"] = json!("2026-01-01T00:00:00Z");
    article["path"] = json!("/synthetic-author/synthetic-2a");
    article["url"] = json!(PUBLIC_URL);
    article
}

fn rollback() -> Expected {
    Expected {
        method: Method::PUT,
        endpoint: PUBLIC_API,
        payload: Some(json!({"article": {"published": false}})),
        reply: Ok((StatusCode::OK, json!({}))),
    }
}

fn missing(endpoint: &'static str) -> Expected {
    Expected {
        method: Method::GET,
        endpoint,
        payload: None,
        reply: Ok((StatusCode::NOT_FOUND, Value::Null)),
    }
}

async fn saved_draft(business: &BusinessStore, review: &DevDraftReview<'_>) {
    let fake = Fake::with([
        owner(),
        post(
            review.disclosure.native(),
            Ok((StatusCode::CREATED, creation(review.disclosure.native()))),
        ),
        get(UNPUBLISHED, json!([unpublished()])),
    ]);
    execute(
        business.dev_draft_pool(),
        &fake,
        TOKEN,
        review,
        &digest(review),
        DevDraftMode::Create,
    )
    .await
    .unwrap();
    fake.done();
}

fn publication_digest(publication: &DevPublication<'_>) -> String {
    publication.preview().unwrap()["approval_sha256"]
        .as_str()
        .unwrap()
        .into()
}

#[tokio::test]
async fn public_put_follows_exact_draft_read_and_public_get() {
    for (choice, native) in [
        (DevDisclosure::None, "no_ai"),
        (DevDisclosure::SomeAi, "some_ai"),
    ] {
        let review = review(choice, 1);
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        saved_draft(&business, &review).await;
        let publication = DevPublication::new(&review, DRAFT).unwrap();
        let draft_digest = digest(&review);
        let digest = publication_digest(&publication);
        assert_ne!(digest, draft_digest);
        let fake = Fake::with([
            owner(),
            get(UNPUBLISHED, json!([unpublished()])),
            publish(native, Ok((StatusCode::OK, json!({})))),
            get(PUBLIC_API, public_article(native)),
        ]);
        let pool = business.dev_draft_pool();
        let outcome = publication
            .execute(pool, &fake, TOKEN, &digest, |_| {})
            .await
            .unwrap();
        fake.done();
        assert!(matches!(&outcome, DevPublicationOutcome::Public {
            account_id: ACCOUNT, article_id: DRAFT, native_disclosure, draft_disclosure_read: false, url, ..
        } if native_disclosure == native && url.as_deref() == Some(PUBLIC_URL)));
        assert_eq!(
            publication
                .execute(pool, &fake, TOKEN, &digest, |_| {})
                .await,
            Ok(outcome)
        );
    }
}

#[tokio::test]
async fn public_write_blocks_on_drift_and_reports_fields() {
    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let mut changed = unpublished();
    changed["title"] = json!("Changed title");
    changed["body_markdown"] = json!("Changed body");
    changed["ai_disclosure_level"] = json!("some_ai");
    let fake = Fake::with([owner(), get(UNPUBLISHED, json!([changed]))]);
    let outcome = publication
        .execute(
            business.dev_draft_pool(),
            &fake,
            TOKEN,
            &publication_digest(&publication),
            |_| {},
        )
        .await
        .unwrap();
    fake.done();
    let outcome = serde_json::to_value(outcome).unwrap();
    assert_eq!(outcome["status"], "blocked");
    assert_eq!(
        outcome["differences"][0],
        json!({
            "field": "title", "expected": TITLE, "observed": "Changed title"
        })
    );
    assert_eq!(outcome["differences"][1]["field"], "body_markdown_sha256");
    assert_eq!(outcome["differences"][2]["field"], "ai_disclosure_level");
}

#[tokio::test]
async fn public_preflight_rechecks_claim_when_another_caller_publishes() {
    use tokio::sync::Notify;

    struct PausedPreflight<'a> {
        fake: Fake,
        entered: &'a Notify,
        resume: &'a Notify,
    }

    impl Transport for PausedPreflight<'_> {
        async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)> {
            if request.url().as_str() == UNPUBLISHED {
                self.entered.notify_one();
                self.resume.notified().await;
            }
            self.fake.send(request).await
        }
    }

    let mut drifted = unpublished();
    drifted["published"] = json!(true);
    for (drafts, read_back) in [
        (json!([]), get(PUBLIC_API, public_article("no_ai"))),
        (json!([drifted]), missing(PUBLIC_API)),
    ] {
        let review = review(DevDisclosure::None, 1);
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        saved_draft(&business, &review).await;
        let publication = DevPublication::new(&review, DRAFT).unwrap();
        let pool = business.dev_draft_pool();
        let digest = publication_digest(&publication);
        let entered = Notify::new();
        let resume = Notify::new();
        let paused = PausedPreflight {
            fake: Fake::with([owner(), get(UNPUBLISHED, drafts)]),
            entered: &entered,
            resume: &resume,
        };
        let winner = Fake::with([
            owner(),
            get(UNPUBLISHED, json!([unpublished()])),
            publish("no_ai", Ok((StatusCode::OK, json!({})))),
            read_back,
        ]);

        let (waiting, published) = tokio::join!(
            publication.execute(pool, &paused, TOKEN, &digest, |_| {}),
            async {
                entered.notified().await;
                let result = publication
                    .execute(pool, &winner, TOKEN, &digest, |_| {})
                    .await;
                resume.notify_one();
                result
            },
        );
        assert!(matches!(
            published,
            Ok(DevPublicationOutcome::Public { .. } | DevPublicationOutcome::Unknown { .. })
        ));
        assert_eq!(waiting, published);
        paused.fake.done();
        winner.done();
    }
}

#[tokio::test]
async fn confirmed_mislabel_rolls_back_through_author_endpoint_and_private_reads() {
    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let digest = publication_digest(&publication);
    let mut mislabeled = public_article("not_disclosed");
    mislabeled
        .as_object_mut()
        .unwrap()
        .remove("ai_disclosure_level");
    let fake = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, json!({})))),
        get(PUBLIC_API, mislabeled),
        rollback(),
        get(UNPUBLISHED, json!([unpublished()])),
        missing(PUBLIC_API),
        missing(PUBLIC_URL),
    ]);
    let pool = business.dev_draft_pool();
    let outcome = publication
        .execute(pool, &fake, TOKEN, &digest, |_| {})
        .await
        .unwrap();
    assert!(matches!(
        &outcome,
        DevPublicationOutcome::RolledBack {
            article_id: DRAFT,
            ..
        }
    ));
    assert_eq!(
        publication
            .execute(pool, &fake, TOKEN, &digest, |_| {})
            .await,
        Ok(outcome)
    );
    fake.done();
}

#[tokio::test]
async fn rollback_status_is_unknown_when_front_matter_can_keep_article_public() {
    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let digest = publication_digest(&publication);
    let mut drift = public_article("no_ai");
    drift["body_markdown"] = json!("--- {published: true}\n---\nChanged");
    let fake = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, json!({})))),
        get(PUBLIC_API, drift),
        rollback(),
        get(UNPUBLISHED, json!([])),
        get(PUBLIC_API, public_article("no_ai")),
        get(PUBLIC_URL, Value::Null),
    ]);
    let pool = business.dev_draft_pool();
    let outcome = publication
        .execute(pool, &fake, TOKEN, &digest, |_| {})
        .await
        .unwrap();
    assert!(
        matches!(&outcome, DevPublicationOutcome::RollbackUnknown { alert, .. } if alert.contains("YAML"))
    );
    assert_eq!(
        publication
            .execute(pool, &fake, TOKEN, &digest, |_| {})
            .await,
        Ok(outcome)
    );
    fake.done();
}

#[tokio::test]
async fn rollback_is_unknown_when_api_returns_404_but_web_page_is_public() {
    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let digest = publication_digest(&publication);
    let pool = business.dev_draft_pool();
    let fake = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, json!({})))),
        get(PUBLIC_API, public_article("some_ai")),
        rollback(),
        get(UNPUBLISHED, json!([unpublished()])),
        missing(PUBLIC_API),
        get(PUBLIC_URL, Value::Null),
    ]);
    let outcome = publication
        .execute(pool, &fake, TOKEN, &digest, |_| {})
        .await;
    assert!(matches!(
        outcome,
        Ok(DevPublicationOutcome::RollbackUnknown { .. })
    ));
    assert_eq!(
        publication
            .execute(pool, &fake, TOKEN, &digest, |_| {})
            .await,
        outcome
    );
    fake.done();
}

#[tokio::test]
async fn rollback_checks_public_absence_even_when_private_lookup_fails() {
    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let fake = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, json!({})))),
        get(PUBLIC_API, public_article("some_ai")),
        rollback(),
        Expected {
            reply: Err(Error::ProviderUnavailable),
            ..get(UNPUBLISHED, Value::Null)
        },
        missing(PUBLIC_API),
        missing(PUBLIC_URL),
    ]);
    assert!(matches!(
        publication
            .execute(
                business.dev_draft_pool(),
                &fake,
                TOKEN,
                &publication_digest(&publication),
                |_| {},
            )
            .await,
        Ok(DevPublicationOutcome::RollbackUnknown { .. })
    ));
    fake.done();
}

#[tokio::test]
async fn alert_and_rollback_precede_the_failed_outcome_write() {
    struct CheckOutcomeWriteOrder<'a> {
        fake: Fake,
        pool: &'a SqlitePool,
    }

    impl Transport for CheckOutcomeWriteOrder<'_> {
        async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)> {
            let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM outcome_write_attempts")
                .fetch_one(self.pool)
                .await
                .unwrap();
            assert_eq!(attempts, 0, "DEV requests must precede outcome persistence");
            self.fake.send(request).await
        }
    }

    let review = review(DevDisclosure::None, 1);
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    saved_draft(&business, &review).await;
    let publication = DevPublication::new(&review, DRAFT).unwrap();
    let digest = publication_digest(&publication);
    let pool = business.dev_draft_pool();
    sqlx::query("CREATE TABLE outcome_write_attempts (native_id INTEGER NOT NULL)")
        .execute(pool)
        .await
        .unwrap();
    // RAISE(FAIL) leaves the preceding marker insert visible when the update fails.
    sqlx::query(
        "CREATE TRIGGER fail_outcome BEFORE UPDATE ON dev_publication_claims
         BEGIN
             INSERT INTO outcome_write_attempts VALUES (NEW.native_id);
             SELECT RAISE(FAIL, 'synthetic outcome write failure');
         END",
    )
    .execute(pool)
    .await
    .unwrap();
    let fake = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, json!({})))),
        get(PUBLIC_API, public_article("some_ai")),
        rollback(),
        get(UNPUBLISHED, json!([unpublished()])),
        missing(PUBLIC_API),
        missing(PUBLIC_URL),
    ]);
    let api = CheckOutcomeWriteOrder { fake, pool };
    let mut alert_sent = false;
    let result = publication
        .execute(pool, &api, TOKEN, &digest, |alert| {
            assert_eq!(
                alert,
                "The public DEV article differs from approval. Check immediately that it is private."
            );
            assert_eq!(api.fake.0.borrow().front().unwrap().payload, rollback().payload);
            alert_sent = true;
        })
        .await;
    assert!(alert_sent);
    assert!(matches!(result, Ok(DevPublicationOutcome::Unknown { .. })));
    api.fake.done();
    let attempts: Vec<i64> = sqlx::query_scalar("SELECT native_id FROM outcome_write_attempts")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(attempts, [DRAFT]);
    assert_eq!(
        publication
            .execute(pool, &api, TOKEN, &digest, |_| {})
            .await,
        result
    );
}

#[tokio::test]
async fn ambiguous_public_write_and_wrong_public_owner_hold_without_resending() {
    for read_back in [missing(PUBLIC_API), {
        let mut unrelated = public_article("some_ai");
        unrelated["user"]["user_id"] = json!(ACCOUNT + 1);
        get(PUBLIC_API, unrelated)
    }] {
        let review = review(DevDisclosure::SomeAi, 1);
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        saved_draft(&business, &review).await;
        let publication = DevPublication::new(&review, DRAFT).unwrap();
        let digest = publication_digest(&publication);
        let fake = Fake::with([
            owner(),
            get(UNPUBLISHED, json!([unpublished()])),
            publish("some_ai", Err(Error::ProviderUnavailable)),
            read_back,
        ]);
        let pool = business.dev_draft_pool();
        for _ in 0..2 {
            assert!(matches!(
                publication
                    .execute(pool, &fake, TOKEN, &digest, |_| {})
                    .await,
                Ok(DevPublicationOutcome::Unknown {
                    article_id: DRAFT,
                    ..
                })
            ));
        }
        fake.done();
    }
}

#[tokio::test]
async fn encrypted_dev_credential_only_admits_its_bound_account() {
    use crate::credentials::{
        Payload, Provider,
        crypto::MasterKey,
        providers::{Verification, VerifiedIdentity},
    };

    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let key = MasterKey::parse(&"42".repeat(32)).unwrap();
    let store = business
        .credential_database()
        .open(Keys::new(key, None).unwrap())
        .await
        .unwrap();
    let owner = Actor::system();
    let credential = store
        .create(
            &owner,
            &Payload::parse(
                Provider::Dev,
                br#"{"account_id":42,"token":"synthetic-key"}"#,
            )
            .unwrap(),
            &Verification {
                identity: VerifiedIdentity::Dev {
                    account: ACCOUNT.to_string(),
                },
                expires_at: None,
            },
        )
        .await
        .unwrap();
    for target in [TargetAction::DevDraftCreate, TargetAction::DevDeliver] {
        assert_eq!(
            store
                .use_dev_draft(&owner, &credential.id, ACCOUNT + 1, target, async |_| {
                    panic!("credential admitted for another account")
                })
                .await,
            Err::<(), _>(Error::Target)
        );
        store
            .use_dev_draft(&owner, &credential.id, ACCOUNT, target, async |token| {
                assert_eq!(token, TOKEN);
                Ok(())
            })
            .await
            .unwrap();
    }

    for (expected_account, expected_username, username, version) in [
        (None, None, "synthetic-author", 2),
        (None, Some("renamed-author"), "renamed-author", 3),
        (Some(ACCOUNT), Some("renamed-again"), "renamed-again", 4),
    ] {
        let fake = Fake::with([get(ME, json!({"id": ACCOUNT, "username": username}))]);
        let verified =
            VerifiedDevKey::verify_with(&fake, TOKEN, expected_account, expected_username)
                .await
                .unwrap();
        fake.done();
        assert_eq!(verified.username(), username);
        let updated = store.save_dev_key(&verified).await.unwrap();
        assert_eq!(updated.id, credential.id);
        assert_eq!(updated.account_label, ACCOUNT.to_string());
        assert_eq!(updated.current_version, Some(version));
        store
            .use_dev_draft(
                &owner,
                &updated.id,
                ACCOUNT,
                TargetAction::DevDeliver,
                async |token| {
                    assert_eq!(token, TOKEN);
                    Ok(())
                },
            )
            .await
            .unwrap();
    }
}
