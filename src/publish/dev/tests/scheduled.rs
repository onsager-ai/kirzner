use super::*;
use crate::publish::PublishError;
use time::{Duration, OffsetDateTime};
use tokio::sync::Notify;

fn due<'a>(draft: &'a DevDraftReview<'a>) -> DevDelivery<'a> {
    DevDelivery::new(draft, OffsetDateTime::now_utc() - Duration::minutes(1)).unwrap()
}

fn approval_hash(delivery: &DevDelivery<'_>) -> String {
    delivery.preview().unwrap()["approval_sha256"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
fn delivery_preview_binds_exact_write_scope_and_rejects_changed_inputs() {
    let unchanged = review(DevDisclosure::None, 1);
    let dispatch_at = OffsetDateTime::now_utc() - Duration::minutes(1);
    let delivery = DevDelivery::new(&unchanged, dispatch_at).unwrap();
    let preview = delivery.preview().unwrap();
    let approved = preview["approval_sha256"].as_str().unwrap();
    let card = &preview["review"];
    assert_eq!(card["action"], "dev.create_draft_and_publish");
    assert_eq!(card["account_id"], ACCOUNT);
    assert_eq!(card["version"], 1);
    assert_eq!(card["disclosure"], "none");
    assert_eq!(card["writer_policy"], "kirzner-only");
    assert_eq!(card["replies_authorized"], false);
    assert_eq!(card["create"]["destination"], ARTICLES);
    assert_eq!(card["create"]["method"], "POST");
    assert_eq!(card["create"]["payload"], payload("no_ai", false));
    assert_eq!(
        card["publish"]["destination"],
        "https://dev.to/api/articles/{verified_creation_id}"
    );
    assert_eq!(card["publish"]["method"], "PUT");
    assert_eq!(card["publish"]["payload"], payload("no_ai", true));
    assert!(delivery.authorize(approved).is_ok());
    assert!(delivery.authorize(&digest(&unchanged)).is_err());
    let legacy = DevPublication::new(&unchanged, DRAFT).unwrap();
    assert!(delivery.authorize(&publication_digest(&legacy)).is_err());
    assert_eq!(approved, sha256(&serde_json::to_vec(card).unwrap()));

    let www = "https://www.marvinzhang.dev/blog/synthetic";
    for (account, version, canonical, title, body, tags, disclosure) in [
        (
            ACCOUNT + 1,
            1,
            CANONICAL,
            TITLE,
            BODY,
            &["rust", "cli"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            2,
            CANONICAL,
            TITLE,
            BODY,
            &["rust", "cli"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            1,
            www,
            TITLE,
            BODY,
            &["rust", "cli"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            1,
            CANONICAL,
            "Changed title",
            BODY,
            &["rust", "cli"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            1,
            CANONICAL,
            TITLE,
            "Changed body",
            &["rust", "cli"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            1,
            CANONICAL,
            TITLE,
            BODY,
            &["cli", "rust"],
            DevDisclosure::None,
        ),
        (
            ACCOUNT,
            1,
            CANONICAL,
            TITLE,
            BODY,
            &["rust", "cli"],
            DevDisclosure::SomeAi,
        ),
    ] {
        let changed =
            DevDraftReview::new(account, version, canonical, title, body, tags, disclosure)
                .unwrap();
        assert!(matches!(
            DevDelivery::new(&changed, dispatch_at)
                .unwrap()
                .authorize(approved),
            Err(PublishError::Business(_))
        ));
    }
    let rescheduled = DevDelivery::new(&unchanged, dispatch_at + Duration::seconds(1)).unwrap();
    assert!(matches!(
        rescheduled.authorize(approved),
        Err(PublishError::Business(_))
    ));
}

#[test]
fn scheduled_invocation_requires_its_own_digest_and_current_utc_window() {
    let draft = review(DevDisclosure::None, 1);
    let now = OffsetDateTime::now_utc();
    let early = DevDelivery::new(&draft, now + Duration::minutes(1)).unwrap();
    assert!(matches!(
        early.authorize(&approval_hash(&early)),
        Err(PublishError::Credential(Error::DevDispatchEarly))
    ));
    let late = DevDelivery::new(&draft, now - Duration::hours(2)).unwrap();
    assert!(matches!(
        late.authorize(&approval_hash(&late)),
        Err(PublishError::Credential(Error::DevDispatchExpired))
    ));
    let other_offset = time::UtcOffset::from_hms(1, 0, 0).unwrap();
    assert!(DevDelivery::new(&draft, now.to_offset(other_offset)).is_err());
}

#[test]
fn canonical_destination_accepts_exact_bare_and_www_blog_urls() {
    for url in [CANONICAL, "https://www.marvinzhang.dev/blog/synthetic"] {
        assert!(valid_canonical_url(url));
    }
    for url in [
        "http://www.marvinzhang.dev/blog/synthetic",
        "https://www.marvinzhang.dev.evil.example/blog/synthetic",
        "https://www.marvinzhang.dev@evil.example/blog/synthetic",
        "https://user@www.marvinzhang.dev/blog/synthetic",
        "https://www.marvinzhang.dev:443/blog/synthetic",
        "https://www.marvinzhang.dev/blog/",
        "https://www.marvinzhang.dev/blog/%2E%2E/synthetic",
        "https://www.marvinzhang.dev/blog/synthetic#fragment",
        "https://www.marvinzhang.dev/blog/synthetic?preview=true",
    ] {
        assert!(!valid_canonical_url(url), "{url}");
    }
}

#[tokio::test]
async fn repeats_and_concurrent_dispatch_send_only_one_create_and_publication() {
    struct PausedWrites {
        fake: Fake,
        entered: Notify,
        resume: Notify,
    }

    impl Transport for PausedWrites {
        async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)> {
            if matches!(*request.method(), Method::POST | Method::PUT) {
                self.entered.notify_one();
                self.resume.notified().await;
            }
            self.fake.send(request).await
        }
    }

    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let pool = business.dev_draft_pool();
    let review = review(DevDisclosure::None, 1);
    let delivery = due(&review);
    let digest = approval_hash(&delivery);
    let approval = delivery.authorize(&digest).unwrap();
    let paused = PausedWrites {
        fake: Fake::with([
            owner(),
            post("no_ai", Ok((StatusCode::CREATED, creation("no_ai")))),
            get(UNPUBLISHED, json!([unpublished()])),
            owner(),
            get(UNPUBLISHED, json!([unpublished()])),
            publish("no_ai", Ok((StatusCode::OK, Value::Null))),
            get(PUBLIC_API, public_article("no_ai")),
        ]),
        entered: Notify::new(),
        resume: Notify::new(),
    };
    let no_requests = Fake::with([]);
    let (result, ()) = tokio::join!(
        delivery.execute(pool, &paused, TOKEN, approval, |_, _| panic!(
            "unexpected alert"
        )),
        async {
            paused.entered.notified().await;
            assert_eq!(
                delivery
                    .execute(pool, &no_requests, TOKEN, approval, |_, _| {})
                    .await,
                Err(Error::DevDraftUnknown)
            );
            paused.resume.notify_one();

            paused.entered.notified().await;
            assert!(matches!(
                delivery
                    .execute(pool, &no_requests, TOKEN, approval, |_, _| {})
                    .await,
                Ok(DevPublicationOutcome::Unknown {
                    article_id: DRAFT,
                    ..
                })
            ));
            paused.resume.notify_one();
        },
    );
    assert!(matches!(
        &result,
        Ok(DevPublicationOutcome::Public { article_id: DRAFT, approval_sha256, .. })
            if approval_sha256 == &digest
    ));
    let legacy = DevPublication::new(&review, DRAFT).unwrap();
    assert!(matches!(
        legacy
            .execute(
                pool,
                &no_requests,
                TOKEN,
                &publication_digest(&legacy),
                |_| {}
            )
            .await,
        Ok(DevPublicationOutcome::Blocked { .. })
    ));
    assert_eq!(
        delivery
            .execute(pool, &no_requests, TOKEN, approval, |_, _| {})
            .await,
        result
    );
    paused.fake.done();
}

#[tokio::test]
async fn reentry_uses_saved_creation_receipt_and_checks_for_drift_again() {
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let pool = business.dev_draft_pool();
    let review = review(DevDisclosure::None, 1);
    let delivery = due(&review);
    let digest = approval_hash(&delivery);
    let approval = delivery.authorize(&digest).unwrap();
    let first = Fake::with([
        owner(),
        post("no_ai", Ok((StatusCode::CREATED, creation("no_ai")))),
        get(UNPUBLISHED, json!([])),
    ]);
    assert_eq!(
        delivery
            .execute(pool, &first, TOKEN, approval, |_, _| {})
            .await,
        Err(Error::DevDraftUnknown)
    );
    first.done();

    let mut edited = unpublished();
    edited["title"] = json!("Synthetic edit");
    let retry = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        owner(),
        get(UNPUBLISHED, json!([edited])),
    ]);
    let outcome = delivery
        .execute(pool, &retry, TOKEN, approval, |_, _| {})
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(outcome).unwrap()["differences"][0]["field"],
        "title"
    );
    retry.done();

    let resumed = Fake::with([
        owner(),
        get(UNPUBLISHED, json!([unpublished()])),
        publish("no_ai", Ok((StatusCode::OK, Value::Null))),
        get(PUBLIC_API, public_article("no_ai")),
    ]);
    assert!(matches!(
        delivery
            .execute(pool, &resumed, TOKEN, approval, |_, _| {})
            .await,
        Ok(DevPublicationOutcome::Public {
            article_id: DRAFT,
            ..
        })
    ));
    resumed.done();
}

#[tokio::test]
async fn delivery_cannot_adopt_a_standalone_draft_or_an_id_claimed_elsewhere() {
    let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
    let pool = business.dev_draft_pool();
    let review = review(DevDisclosure::None, 1);
    saved_draft(&business, &review).await;
    let delivery = due(&review);
    let digest = approval_hash(&delivery);
    let approval = delivery.authorize(&digest).unwrap();
    let no_requests = Fake::with([]);
    assert_eq!(
        delivery
            .execute(pool, &no_requests, TOKEN, approval, |_, _| {})
            .await,
        Err(Error::DevDraftHeld)
    );

    let other_url = "https://www.marvinzhang.dev/blog/other-synthetic";
    let other = DevDraftReview::new(
        ACCOUNT,
        2,
        other_url,
        TITLE,
        BODY,
        &["rust", "cli"],
        DevDisclosure::None,
    )
    .unwrap();
    let other = due(&other);
    let digest = approval_hash(&other);
    let approval = other.authorize(&digest).unwrap();
    let mut duplicate = post("no_ai", Ok((StatusCode::CREATED, creation("no_ai"))));
    duplicate.payload.as_mut().unwrap()["article"]["canonical_url"] = json!(other_url);
    duplicate.reply.as_mut().unwrap().1["canonical_url"] = json!(other_url);
    let fake = Fake::with([owner(), duplicate]);
    for _ in 0..2 {
        assert_eq!(
            other.execute(pool, &fake, TOKEN, approval, |_, _| {}).await,
            Err(Error::DevDraftUnknown)
        );
    }
    fake.done();
}

#[tokio::test]
async fn missing_or_unverified_creation_response_holds_the_whole_delivery() {
    let mut wrong = creation("some_ai");
    wrong["user"]["user_id"] = json!(ACCOUNT + 1);
    for reply in [
        Err(Error::ProviderUnavailable),
        Ok((StatusCode::CREATED, wrong)),
        Ok((StatusCode::CREATED, creation("no_ai"))),
    ] {
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        let pool = business.dev_draft_pool();
        let review = review(DevDisclosure::SomeAi, 1);
        let delivery = due(&review);
        let digest = approval_hash(&delivery);
        let approval = delivery.authorize(&digest).unwrap();
        let fake = Fake::with([owner(), post("some_ai", reply)]);
        for _ in 0..2 {
            assert_eq!(
                delivery
                    .execute(pool, &fake, TOKEN, approval, |_, _| {})
                    .await,
                Err(Error::DevDraftUnknown)
            );
        }
        fake.done();
    }
}

#[tokio::test]
async fn scheduled_publication_rolls_back_on_mismatch_and_holds_uncertain_writes() {
    for mismatch in [false, true] {
        let business = BusinessStore::connect("sqlite::memory:").await.unwrap();
        let pool = business.dev_draft_pool();
        let review = review(DevDisclosure::None, 1);
        let delivery = due(&review);
        let digest = approval_hash(&delivery);
        let approval = delivery.authorize(&digest).unwrap();
        let mut expected = vec![
            owner(),
            post("no_ai", Ok((StatusCode::CREATED, creation("no_ai")))),
            get(UNPUBLISHED, json!([unpublished()])),
            owner(),
            get(UNPUBLISHED, json!([unpublished()])),
            publish("no_ai", Err(Error::ProviderUnavailable)),
        ];
        if mismatch {
            expected.extend([
                get(PUBLIC_API, public_article("some_ai")),
                rollback(),
                get(UNPUBLISHED, json!([unpublished()])),
                missing(PUBLIC_API),
                missing(PUBLIC_URL),
            ]);
        } else {
            expected.push(missing(PUBLIC_API));
        }
        let fake = Fake::with(expected);
        let mut alerted = false;
        let result = delivery
            .execute(pool, &fake, TOKEN, approval, |id, _| {
                assert_eq!(id, DRAFT);
                assert_eq!(fake.0.borrow().front().unwrap().method, Method::PUT);
                alerted = true;
            })
            .await;
        assert_eq!(alerted, mismatch);
        if mismatch {
            assert!(matches!(
                result,
                Ok(DevPublicationOutcome::RolledBack { .. })
            ));
        } else {
            assert!(matches!(result, Ok(DevPublicationOutcome::Unknown { .. })));
        }
        assert_eq!(
            delivery
                .execute(pool, &fake, TOKEN, approval, |_, _| panic!(
                    "unexpected alert"
                ))
                .await,
            result
        );
        fake.done();
    }
}
