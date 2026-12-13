use super::publication::{WRITER_POLICY, WRITER_RULE};
use super::{
    ARTICLES, Actor, BusinessStore, DevDraftMode, DevDraftOutcome, DevDraftReview, DevPublication,
    DevPublicationOutcome, DevResult, Error, Keys, Result, SqlitePool, TargetAction, Transport,
    Value, draft_claim, execute_approved, invalid, json, live, sha256,
};
use time::{Duration, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

struct DispatchWindow {
    start: OffsetDateTime,
    end: OffsetDateTime,
}

impl DispatchWindow {
    fn check_at(&self, now: OffsetDateTime) -> DevResult<()> {
        if now < self.start {
            return Err(Error::DevDispatchEarly);
        }
        if now >= self.end {
            return Err(Error::DevDispatchExpired);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) struct DevApproval<'a> {
    pub(super) digest: &'a str,
    pub(super) delivery_content: Option<&'a str>,
    window: Option<&'a DispatchWindow>,
    #[cfg(test)]
    pub(in crate::publish::dev) now: fn() -> OffsetDateTime,
}

impl<'a> DevApproval<'a> {
    pub(super) fn standalone(digest: &'a str) -> Self {
        Self {
            digest,
            delivery_content: None,
            window: None,
            #[cfg(test)]
            now: OffsetDateTime::now_utc,
        }
    }

    pub(super) fn check_window(&self) -> DevResult<()> {
        if let Some(window) = self.window {
            #[cfg(test)]
            let now = (self.now)();
            #[cfg(not(test))]
            let now = OffsetDateTime::now_utc();
            window.check_at(now)?;
        }
        Ok(())
    }
}

pub struct DevDelivery<'a> {
    draft: &'a DevDraftReview<'a>,
    draft_content: String,
    window: DispatchWindow,
}

impl<'a> DevDelivery<'a> {
    pub fn new(draft: &'a DevDraftReview<'a>, dispatch_at: OffsetDateTime) -> Result<Self> {
        if dispatch_at.offset() != UtcOffset::UTC {
            return Err(invalid("DEV dispatch time must be UTC"));
        }
        let end = dispatch_at
            .checked_add(Duration::hours(2))
            .ok_or_else(|| invalid("DEV dispatch time is out of range"))?;
        Ok(Self {
            draft,
            draft_content: sha256(&serde_json::to_vec(&draft.review())?),
            window: DispatchWindow {
                start: dispatch_at,
                end,
            },
        })
    }

    fn review(&self) -> Result<Value> {
        let format_time = |at: OffsetDateTime| {
            at.format(&Rfc3339)
                .map_err(|_| invalid("DEV dispatch time is out of range"))
        };
        Ok(json!({
            "action": "dev.create_draft_and_publish",
            "account_id": self.draft.account_id,
            "version": self.draft.version,
            "disclosure": self.draft.disclosure,
            "writer_policy": WRITER_POLICY,
            "dispatch_at": format_time(self.window.start)?,
            "dispatch_before": format_time(self.window.end)?,
            "replies_authorized": false,
            "create": {
                "destination": ARTICLES,
                "method": "POST",
                "payload": self.draft.payload(false)
            },
            "publish": {
                "destination": format!("{ARTICLES}/{{verified_creation_id}}"),
                "method": "PUT",
                "payload": self.draft.payload(true)
            }
        }))
    }

    pub fn preview(&self) -> Result<Value> {
        let review = self.review()?;
        Ok(json!({
            "status": "offline_delivery_preview",
            "approval_sha256": sha256(&serde_json::to_vec(&review)?),
            "review": review,
            "writer_rule": WRITER_RULE
        }))
    }

    pub(super) fn authorize<'b>(&'b self, approval_hash: &'b str) -> Result<DevApproval<'b>> {
        if sha256(&serde_json::to_vec(&self.review()?)?) != approval_hash {
            return Err(invalid(
                "DEV approval hash does not match the delivery preview",
            ));
        }
        Ok(DevApproval {
            digest: approval_hash,
            delivery_content: Some(&self.draft_content),
            window: Some(&self.window),
            #[cfg(test)]
            now: OffsetDateTime::now_utc,
        })
    }

    pub fn dispatch_expired(&self) -> bool {
        OffsetDateTime::now_utc() >= self.window.end
    }

    pub async fn deliver(
        &self,
        store: &BusinessStore,
        load_keys: impl FnOnce() -> DevResult<Keys>,
        credential: &str,
        approval_hash: &str,
        alert_operator: impl FnOnce(i64, &str),
    ) -> Result<DevPublicationOutcome> {
        let approval = self.authorize(approval_hash)?;
        if let Err(error) = approval.check_window() {
            return Ok(self
                .recover(store.dev_draft_pool(), &approval, error)
                .await?);
        }
        let api = live()?;
        let credentials = store.credential_database().open(load_keys()?).await?;
        let mut article_id = None;
        let result = credentials
            .use_dev_draft(
                &Actor::system(),
                credential,
                self.draft.account_id,
                TargetAction::DevDeliver,
                async |token| {
                    let outcome = self
                        .execute(
                            store.dev_draft_pool(),
                            &api,
                            token,
                            approval,
                            alert_operator,
                        )
                        .await?;
                    article_id = outcome.article_id();
                    Ok(outcome)
                },
            )
            .await;
        match (result, article_id) {
            (Err(_), Some(id)) => Ok(DevPublicationOutcome::unknown(id)),
            (result, _) => Ok(result?),
        }
    }

    pub(super) async fn execute(
        &self,
        pool: &SqlitePool,
        api: &impl Transport,
        token: &str,
        approval: DevApproval<'_>,
        alert_operator: impl FnOnce(i64, &str),
    ) -> DevResult<DevPublicationOutcome> {
        if let Err(error) = approval.check_window() {
            return self.recover(pool, &approval, error).await;
        }
        let DevDraftOutcome::DraftCreated { draft_id, .. } =
            execute_approved(pool, api, token, self.draft, approval, DevDraftMode::Create).await?
        else {
            return Err(Error::DevDraftUnknown);
        };
        let publication = DevPublication::new(self.draft, draft_id).map_err(|_| Error::Database)?;
        publication
            .execute_approved(pool, api, token, approval, approval.digest, |alert| {
                alert_operator(draft_id, alert);
            })
            .await
    }

    async fn recover(
        &self,
        pool: &SqlitePool,
        approval: &DevApproval<'_>,
        window_error: Error,
    ) -> DevResult<DevPublicationOutcome> {
        if window_error != Error::DevDispatchExpired {
            return Err(window_error);
        }
        let Some(claim) = draft_claim(pool, self.draft).await? else {
            return Err(window_error);
        };
        if !claim.matches(approval.digest, approval.delivery_content) {
            return Err(window_error);
        }
        let Some(id) = claim.native_id.filter(|_| claim.confirmed_at.is_some()) else {
            return Err(Error::DevDraftUnknown);
        };
        let publication = DevPublication::new(self.draft, id).map_err(|_| Error::Database)?;
        publication
            .existing_claim(pool, *approval, &claim)
            .await?
            .ok_or(window_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_window_includes_start_and_excludes_end() {
        let start = OffsetDateTime::UNIX_EPOCH;
        let end = start + Duration::hours(2);
        let window = DispatchWindow { start, end };
        let tick = Duration::nanoseconds(1);
        assert_eq!(window.check_at(start - tick), Err(Error::DevDispatchEarly));
        assert_eq!(window.check_at(start), Ok(()));
        assert_eq!(window.check_at(end - tick), Ok(()));
        assert_eq!(window.check_at(end), Err(Error::DevDispatchExpired));
    }
}
