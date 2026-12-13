use super::{
    ARTICLES, Actor, BusinessStore, Claim, DevApproval, DevDraftReview, DevResult, Error, Keys,
    Method, Result, SqlitePool, StatusCode, TargetAction, Transport, UNPUBLISHED, Value,
    authenticate, build_request, draft_claim, has_front_matter_delimiter, invalid, json, live,
    request, send_request, sha256, web_article_absent,
};
use serde::{Deserialize, Serialize};

pub(super) const WRITER_RULE: &str = "Edit this draft only in Kirzner. Leave the DEV editor and other integrations untouched. DEV cannot make publication conditional on the draft revision.";
pub(super) const WRITER_POLICY: &str = "kirzner-only";

pub struct DevPublication<'a> {
    draft: &'a DevDraftReview<'a>,
    draft_id: i64,
}

#[derive(sqlx::FromRow)]
struct PublicationClaim {
    approval_sha256: String,
    outcome_json: Option<String>,
    #[sqlx(default)]
    draft_approval_sha256: Option<String>,
}

impl<'a> DevPublication<'a> {
    pub fn new(draft: &'a DevDraftReview<'a>, draft_id: i64) -> Result<Self> {
        if draft_id <= 0 {
            return Err(invalid("DEV requires a positive saved draft ID"));
        }
        Ok(Self { draft, draft_id })
    }

    fn endpoint(&self) -> String {
        format!("{ARTICLES}/{}", self.draft_id)
    }

    fn review(&self) -> Value {
        let mut review = self.draft.review();
        review["destination"] = json!(self.endpoint());
        review["method"] = json!("PUT");
        review["draft_id"] = json!(self.draft_id);
        review["writer_policy"] = json!(WRITER_POLICY);
        review["payload"] = self.draft.payload(true);
        review
    }

    pub fn preview(&self) -> Result<Value> {
        let review = self.review();
        Ok(json!({
            "status": "offline_publication_preview",
            "approval_sha256": sha256(&serde_json::to_vec(&review)?),
            "review": review,
            "writer_rule": WRITER_RULE,
            "draft_disclosure_evidence": "DEV's unpublished list omits native disclosure. Kirzner requires a matching creation receipt and checks native disclosure again on the public article."
        }))
    }

    pub async fn publish(
        &self,
        store: &BusinessStore,
        keys: Keys,
        credential: &str,
        approval_hash: &str,
        alert_operator: impl FnOnce(&str),
    ) -> Result<DevPublicationOutcome> {
        if sha256(&serde_json::to_vec(&self.review())?) != approval_hash {
            return Err(invalid(
                "DEV approval hash does not match the public request",
            ));
        }
        let api = live()?;
        let credentials = store.credential_database().open(keys).await?;
        let mut has_publication_outcome = false;
        let result = credentials
            .use_dev_draft(
                &Actor::system(),
                credential,
                self.draft.account_id,
                TargetAction::DevPublish,
                async |token| {
                    let outcome = self
                        .execute(
                            store.dev_draft_pool(),
                            &api,
                            token,
                            approval_hash,
                            alert_operator,
                        )
                        .await;
                    has_publication_outcome = outcome.as_ref().is_ok_and(|outcome| {
                        !matches!(outcome, DevPublicationOutcome::Blocked { .. })
                    });
                    outcome
                },
            )
            .await;
        match result {
            Err(_) if has_publication_outcome => Ok(self.unknown()),
            result => result.map_err(Into::into),
        }
    }

    pub(super) async fn execute(
        &self,
        pool: &SqlitePool,
        api: &impl Transport,
        token: &str,
        approval_hash: &str,
        alert_operator: impl FnOnce(&str),
    ) -> DevResult<DevPublicationOutcome> {
        let draft_digest =
            sha256(&serde_json::to_vec(&self.draft.review()).map_err(|_| Error::Invalid)?);
        self.execute_approved(
            pool,
            api,
            token,
            DevApproval::standalone(approval_hash),
            &draft_digest,
            alert_operator,
        )
        .await
    }

    pub(super) async fn execute_approved(
        &self,
        pool: &SqlitePool,
        api: &impl Transport,
        token: &str,
        approval: DevApproval<'_>,
        draft_digest: &str,
        alert_operator: impl FnOnce(&str),
    ) -> DevResult<DevPublicationOutcome> {
        let approval_hash = approval.digest;
        let receipt = draft_claim(pool, self.draft).await?.filter(|claim| {
            claim.native_id == Some(self.draft_id)
                && claim.confirmed_at.is_some()
                && claim.matches(draft_digest, approval.delivery_content)
        });
        let Some(receipt) = receipt else {
            return Ok(DevPublicationOutcome::Blocked {
                reason: "This approval needs a confirmed Kirzner draft for the same account, ID and version.".into(),
                differences: Vec::new(),
            });
        };

        if let Some(outcome) = self.existing_claim(pool, approval, &receipt).await? {
            return Ok(outcome);
        }

        authenticate(api, token, self.draft.account_id).await?;
        let drafts = request(
            api,
            Some(token),
            Method::GET,
            UNPUBLISHED,
            None,
            StatusCode::OK,
        )
        .await?;
        let Some(draft) = self.read_draft(&drafts) else {
            if let Some(outcome) = self.existing_claim(pool, approval, &receipt).await? {
                return Ok(outcome);
            }
            return Ok(DevPublicationOutcome::Blocked {
                reason:
                    "DEV did not return exactly one unpublished-list row for the approved draft ID."
                        .into(),
                differences: Vec::new(),
            });
        };
        let mut differences = self.differences(draft, "tag_list");
        compare(
            &mut differences,
            "published",
            &json!(false),
            &draft["published"],
        );
        if let Some(disclosure) = draft.get("ai_disclosure_level") {
            compare(
                &mut differences,
                "ai_disclosure_level",
                &json!(self.draft.disclosure.native()),
                disclosure,
            );
        }
        if !differences.is_empty() {
            if let Some(outcome) = self.existing_claim(pool, approval, &receipt).await? {
                return Ok(outcome);
            }
            return Ok(DevPublicationOutcome::Blocked {
                reason: "The saved DEV draft differs from the approved fields.".into(),
                differences,
            });
        }

        let endpoint = self.endpoint();
        let request_to_publish = build_request(
            Some(token),
            Method::PUT,
            &endpoint,
            Some(&self.draft.payload(true)),
        )?;
        approval.check_window()?;
        let inserted = sqlx::query(
            "INSERT INTO dev_publication_claims
                (native_id, account_id, approval_sha256, draft_approval_sha256)
             VALUES (?, ?, ?, ?) ON CONFLICT (native_id) DO NOTHING",
        )
        .bind(self.draft_id)
        .bind(self.draft.account_id)
        .bind(approval_hash)
        .bind(&receipt.review_sha256)
        .execute(pool)
        .await?;
        if inserted.rows_affected() != 1 {
            return Ok(self
                .existing_claim(pool, approval, &receipt)
                .await?
                .unwrap_or_else(|| self.unknown()));
        }

        if let Err(error) = approval.check_window() {
            // This caller owns the inserted claim and has not sent a PUT.
            // Keep the verified draft receipt for a fresh approval.
            sqlx::query(
                "DELETE FROM dev_publication_claims
                 WHERE native_id = ? AND account_id = ? AND approval_sha256 = ?
                   AND draft_approval_sha256 = ?
                   AND outcome_json IS NULL",
            )
            .bind(self.draft_id)
            .bind(self.draft.account_id)
            .bind(approval_hash)
            .bind(&receipt.review_sha256)
            .execute(pool)
            .await?;
            return Err(error);
        }
        // The response to PUT is not publication evidence. Even a lost response
        // can be followed by a confirmed public read of the same article.
        let _ = send_request(api, request_to_publish, StatusCode::OK).await;
        let Ok(public) = request(api, None, Method::GET, &endpoint, None, StatusCode::OK).await
        else {
            return Ok(self.unknown());
        };
        if public["type_of"] != "article" || !self.same_owner_and_id(&public) {
            return Ok(self.unknown());
        }
        let mut differences = self.differences(&public, "tags");
        if let Some(published) = public.get("published") {
            compare(&mut differences, "published", &json!(true), published);
        }
        compare(
            &mut differences,
            "ai_disclosure_level",
            &json!(self.draft.disclosure.native()),
            &public["ai_disclosure_level"],
        );
        let outcome = if differences.is_empty() {
            DevPublicationOutcome::Public {
                article_id: self.draft_id,
                account_id: self.draft.account_id,
                approval_sha256: approval_hash.into(),
                verified_at: crate::credentials::timestamp(time::OffsetDateTime::now_utc()),
                url: public_article_url(&public),
                native_disclosure: self.draft.disclosure.native().into(),
                draft_disclosure_read: draft.get("ai_disclosure_level").is_some(),
            }
        } else {
            let yaml = public["body_markdown"]
                .as_str()
                .is_some_and(has_front_matter_delimiter);
            let alert = if yaml {
                "The public DEV article contains leading YAML that can defeat unpublishing. Check immediately that the article is private."
            } else {
                "The public DEV article differs from approval. Check immediately that it is private."
            };
            alert_operator(alert);
            // The existing claim holds further attempts while rollback is in flight.
            if self
                .rollback(
                    api,
                    token,
                    &endpoint,
                    public_article_url(&public).as_deref(),
                )
                .await
            {
                DevPublicationOutcome::RolledBack {
                    article_id: self.draft_id,
                    alert: if yaml {
                        "The public DEV article contained unexpected leading YAML. Kirzner independently confirmed it is now private."
                    } else {
                        "The public DEV article differed from approval. Kirzner independently confirmed it is now private."
                    }.into(),
                    differences,
                }
            } else {
                DevPublicationOutcome::RollbackUnknown {
                    article_id: self.draft_id,
                    alert: alert.into(),
                    differences,
                }
            }
        };
        if self.record(pool, &outcome).await.is_err() {
            return Ok(self.unknown());
        }
        Ok(outcome)
    }

    async fn rollback(
        &self,
        api: &impl Transport,
        token: &str,
        endpoint: &str,
        public_url: Option<&str>,
    ) -> bool {
        // The dedicated unpublish endpoint is restricted to elevated users.
        // The author update changes visibility while preserving stored content.
        let payload = json!({"article": {"published": false}});
        let _ = request(
            api,
            Some(token),
            Method::PUT,
            endpoint,
            Some(&payload),
            StatusCode::OK,
        )
        .await;
        let private_verified = request(
            api,
            Some(token),
            Method::GET,
            UNPUBLISHED,
            None,
            StatusCode::OK,
        )
        .await
        .is_ok_and(|drafts| {
            self.read_draft(&drafts)
                .is_some_and(|draft| self.same_owner_and_id(draft) && draft["published"] == false)
        });
        let api_absent = request(
            api,
            None,
            Method::GET,
            endpoint,
            None,
            StatusCode::NOT_FOUND,
        )
        .await
        .is_ok();
        let web_absent = if let Some(url) = public_url {
            web_article_absent(api, url).await
        } else {
            true
        };
        private_verified && api_absent && web_absent
    }

    fn read_draft<'b>(&self, response: &'b Value) -> Option<&'b Value> {
        let mut matching = response
            .as_array()?
            .iter()
            .filter(|article| article["id"].as_i64() == Some(self.draft_id));
        let draft = matching.next()?;
        (draft["type_of"] == "article" && matching.next().is_none()).then_some(draft)
    }

    fn same_owner_and_id(&self, article: &Value) -> bool {
        article["id"].as_i64() == Some(self.draft_id)
            && article["user"]["user_id"].as_i64() == Some(self.draft.account_id)
    }

    fn differences(&self, article: &Value, tag_field: &str) -> Vec<Difference> {
        let mut changed = Vec::new();
        compare(
            &mut changed,
            "account_id",
            &json!(self.draft.account_id),
            &article["user"]["user_id"],
        );
        compare(
            &mut changed,
            "organization",
            &Value::Null,
            &article["organization"],
        );
        compare(
            &mut changed,
            "title",
            &self.draft.article["title"],
            &article["title"],
        );
        compare(
            &mut changed,
            "canonical_url",
            &self.draft.article["canonical_url"],
            &article["canonical_url"],
        );
        compare(
            &mut changed,
            "tags",
            &self.draft.article["tags"],
            &article[tag_field],
        );
        let markdown_hash = |body: &Value| json!(body.as_str().map(|text| sha256(text.as_bytes())));
        compare(
            &mut changed,
            "body_markdown_sha256",
            &markdown_hash(&self.draft.article["body_markdown"]),
            &markdown_hash(&article["body_markdown"]),
        );
        changed
    }

    fn unknown(&self) -> DevPublicationOutcome {
        DevPublicationOutcome::unknown(self.draft_id)
    }

    pub(super) async fn existing_claim(
        &self,
        pool: &SqlitePool,
        approval: DevApproval<'_>,
        receipt: &Claim,
    ) -> DevResult<Option<DevPublicationOutcome>> {
        let approval_hash = approval.digest;
        let Some(saved): Option<PublicationClaim> = sqlx::query_as(
            "SELECT * FROM dev_publication_claims WHERE native_id = ? AND account_id = ?",
        )
        .bind(self.draft_id)
        .bind(self.draft.account_id)
        .fetch_optional(pool)
        .await?
        else {
            return Ok(None);
        };
        if saved.approval_sha256 != approval_hash {
            return Err(Error::DevDraftHeld);
        }
        let same_receipt = match saved.draft_approval_sha256 {
            Some(hash) => hash == receipt.review_sha256,
            None => approval.delivery_content.is_none() || approval_hash == receipt.review_sha256,
        };
        if !same_receipt {
            return Err(Error::Database);
        }
        let Some(json) = saved.outcome_json else {
            return Ok(Some(self.unknown()));
        };
        let outcome: DevPublicationOutcome =
            serde_json::from_str(&json).map_err(|_| Error::Database)?;
        if outcome.article_id() != Some(self.draft_id) {
            return Err(Error::Database);
        }
        if let DevPublicationOutcome::Public {
            account_id,
            approval_sha256,
            ..
        } = &outcome
            && (*account_id != self.draft.account_id || approval_sha256 != approval_hash)
        {
            return Err(Error::Database);
        }
        Ok(Some(outcome))
    }

    async fn record(&self, pool: &SqlitePool, outcome: &DevPublicationOutcome) -> DevResult<()> {
        sqlx::query("UPDATE dev_publication_claims SET outcome_json = ? WHERE native_id = ? AND account_id = ?")
            .bind(serde_json::to_string(outcome).map_err(|_| Error::Database)?)
            .bind(self.draft_id)
            .bind(self.draft.account_id)
            .execute(pool)
            .await?;
        Ok(())
    }
}

// Construct the anonymous web lookup from a simple Forem article path. Ignore
// other URL forms, including credentials, query strings and preview links.
fn public_article_url(article: &Value) -> Option<String> {
    let path = article["path"].as_str()?;
    let (author, slug) = path.strip_prefix('/')?.split_once('/')?;
    if [author, slug].into_iter().any(|part| {
        part.is_empty()
            || !part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    }) {
        return None;
    }
    let url = format!("https://dev.to{path}");
    (article["url"].as_str() == Some(url.as_str())).then_some(url)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Difference {
    field: String,
    expected: Value,
    observed: Value,
}

fn compare(differences: &mut Vec<Difference>, field: &str, expected: &Value, observed: &Value) {
    if expected != observed {
        differences.push(Difference {
            field: field.into(),
            expected: expected.clone(),
            observed: observed.clone(),
        });
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DevPublicationOutcome {
    Blocked {
        reason: String,
        differences: Vec<Difference>,
    },
    Unknown {
        article_id: i64,
        alert: String,
    },
    Public {
        article_id: i64,
        account_id: i64,
        approval_sha256: String,
        verified_at: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        native_disclosure: String,
        draft_disclosure_read: bool,
    },
    RolledBack {
        article_id: i64,
        alert: String,
        differences: Vec<Difference>,
    },
    RollbackUnknown {
        article_id: i64,
        alert: String,
        differences: Vec<Difference>,
    },
}

impl DevPublicationOutcome {
    pub(super) fn unknown(article_id: i64) -> Self {
        Self::Unknown {
            article_id,
            alert: "DEV publication is unverified. Check the approved article in DEV before taking further action.".into(),
        }
    }

    pub(super) fn article_id(&self) -> Option<i64> {
        match *self {
            Self::Blocked { .. } => None,
            Self::Unknown { article_id, .. }
            | Self::Public { article_id, .. }
            | Self::RolledBack { article_id, .. }
            | Self::RollbackUnknown { article_id, .. } => Some(article_id),
        }
    }
}
