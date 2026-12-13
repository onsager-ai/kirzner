mod delivery;
mod publication;
pub use delivery::DevDelivery;
pub use publication::{DevPublication, DevPublicationOutcome};

use super::{Result, invalid, sha256};
use crate::{
    BusinessStore,
    campaign::{bounded_body, provider_client},
    credentials::{self, Actor, Error, TargetAction, crypto::Keys, providers::check_status},
};
use delivery::DevApproval;
use reqwest::{Client, Method, Request, StatusCode, header::HeaderValue};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use url::Url;

const ARTICLES: &str = "https://dev.to/api/articles";
const UNPUBLISHED: &str = "https://dev.to/api/articles/me/unpublished";
const ME: &str = "https://dev.to/api/users/me";

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DevDisclosure {
    None,
    SomeAi,
}

impl DevDisclosure {
    fn native(self) -> &'static str {
        match self {
            // Forem suppresses the public badge for no_ai. Its default,
            // not_disclosed, does not record the owner's authorship decision.
            Self::None => "no_ai",
            Self::SomeAi => "some_ai",
        }
    }
}

pub struct DevDraftReview<'a> {
    account_id: i64,
    version: u32,
    canonical_url: &'a str,
    disclosure: DevDisclosure,
    article: Value,
}

impl<'a> DevDraftReview<'a> {
    pub fn new(
        account_id: i64,
        version: u32,
        canonical_url: &'a str,
        title: &str,
        body_markdown: &str,
        tags: &[&str],
        disclosure: DevDisclosure,
    ) -> Result<Self> {
        if account_id <= 0 || version == 0 {
            return Err(invalid("DEV requires a positive account ID and version"));
        }
        if !valid_canonical_url(canonical_url) {
            return Err(invalid(
                "DEV canonical URL must be the exact HTTPS marvinzhang.dev or www.marvinzhang.dev blog entry URL",
            ));
        }
        if title.trim().is_empty() || title.chars().any(char::is_control) {
            return Err(invalid("DEV requires a single-line article title"));
        }
        if body_markdown.trim().is_empty() || body_markdown.contains('\0') {
            return Err(invalid("DEV requires a nonempty Markdown body"));
        }
        // Forem's YAML parser also accepts an inline mapping on the opening
        // line. Reject every leading delimiter and send the original bytes.
        if has_front_matter_delimiter(body_markdown) {
            return Err(invalid("DEV Markdown must start without YAML front matter"));
        }
        if tags.len() > 4
            || tags.iter().enumerate().any(|(index, tag)| {
                tag.is_empty()
                    || !tag
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    || tags[..index].contains(tag)
            })
        {
            return Err(invalid(
                "DEV requires up to four distinct lowercase alphanumeric tags",
            ));
        }
        Ok(Self {
            account_id,
            version,
            canonical_url,
            disclosure,
            article: json!({
                "title": title,
                "body_markdown": body_markdown,
                "published": false,
                "canonical_url": canonical_url,
                "tags": tags,
                "ai_disclosure_level": disclosure.native()
            }),
        })
    }

    fn review(&self) -> Value {
        json!({
            "destination": ARTICLES,
            "method": "POST",
            "account_id": self.account_id,
            "version": self.version,
            "disclosure": self.disclosure,
            "payload": self.payload(false)
        })
    }

    fn payload(&self, published: bool) -> Value {
        let mut article = self.article.clone();
        article["published"] = json!(published);
        json!({"article": article})
    }

    /// The digest identifies the reviewed inputs. Passing it to the owner CLI
    /// explicitly approves only creation of this unpublished draft.
    pub fn preview(&self) -> Result<Value> {
        let review = self.review();
        Ok(json!({
            "status": "offline_preview",
            "review_sha256": sha256(&serde_json::to_vec(&review)?),
            "review": review
        }))
    }

    fn matches_article(&self, article: &Value, tag_field: &str) -> bool {
        article["type_of"] == "article"
            && article["user"]["user_id"].as_i64() == Some(self.account_id)
            && article["title"] == self.article["title"]
            && article["body_markdown"] == self.article["body_markdown"]
            && article["canonical_url"] == self.canonical_url
            && article[tag_field] == self.article["tags"]
            && article.get("organization").is_none_or(Value::is_null)
    }

    fn creation_id(&self, article: &Value) -> Option<i64> {
        // Forem's create/show view includes disclosure but omits the published
        // boolean. The unpublished list is the evidence of visibility.
        if self.matches_article(article, "tags")
            && article["ai_disclosure_level"] == self.disclosure.native()
            && article.get("published").is_none_or(|value| value == false)
            && article.get("published_at").is_some_and(Value::is_null)
        {
            article["id"].as_i64().filter(|id| *id > 0)
        } else {
            None
        }
    }

    fn matches_unpublished(&self, article: &Value) -> bool {
        self.matches_article(article, "tag_list")
            && article["published"] == false
            // The current list omits this field. If it does return one, an
            // explicit mismatch supersedes the earlier creation evidence.
            && article
                .get("ai_disclosure_level")
                .is_none_or(|value| value == self.disclosure.native())
    }
}

fn has_front_matter_delimiter(markdown: &str) -> bool {
    markdown
        .trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace())
        .starts_with("---")
}

fn valid_canonical_url(input: &str) -> bool {
    Url::parse(input).is_ok_and(|url| {
        url.as_str() == input
            && input
                .strip_prefix("https://marvinzhang.dev/blog/")
                .or_else(|| input.strip_prefix("https://www.marvinzhang.dev/blog/"))
                .is_some_and(|path| !path.trim_matches('/').is_empty())
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DevDraftMode {
    Create,
    Reconcile,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DevDraftOutcome {
    Unknown,
    DraftCreated {
        account_id: i64,
        draft_id: i64,
        version: u32,
        review_sha256: String,
        disclosure_at_creation: DevDisclosure,
        native_disclosure_at_creation: &'static str,
        confirmed_unpublished_at: String,
    },
}

pub async fn execute_dev_draft(
    store: &BusinessStore,
    keys: Keys,
    credential: &str,
    review: &DevDraftReview<'_>,
    approval_hash: &str,
    mode: DevDraftMode,
) -> Result<DevDraftOutcome> {
    if sha256(&serde_json::to_vec(&review.review())?) != approval_hash {
        return Err(invalid(
            "DEV approval hash does not match the draft preview",
        ));
    }
    let api = live()?;
    let credentials = store.credential_database().open(keys).await?;
    let pool = store.dev_draft_pool();
    let outcome = credentials
        .use_dev_draft(
            &Actor::system(),
            credential,
            review.account_id,
            if mode == DevDraftMode::Create {
                TargetAction::DevDraftCreate
            } else {
                TargetAction::DevDraftRead
            },
            async |token| execute(pool, &api, token, review, approval_hash, mode).await,
        )
        .await;
    match outcome {
        Err(credentials::Error::DevDraftUnknown) => Ok(DevDraftOutcome::Unknown),
        other => Ok(other?),
    }
}

type DevResult<T> = std::result::Result<T, Error>;

#[derive(sqlx::FromRow)]
struct Claim {
    review_sha256: String,
    native_id: Option<i64>,
    confirmed_at: Option<String>,
    #[sqlx(default)]
    delivery_content_sha256: Option<String>,
}

impl Claim {
    fn matches(&self, digest: &str, delivery_content: Option<&str>) -> bool {
        self.review_sha256 == digest
            || (self.confirmed_at.is_some()
                && delivery_content.is_some()
                && self.delivery_content_sha256.as_deref() == delivery_content)
    }
}

async fn draft_claim(pool: &SqlitePool, review: &DevDraftReview<'_>) -> DevResult<Option<Claim>> {
    // Read-only recovery also works on workspaces created before the optional
    // scheduled content binding was added.
    Ok(
        sqlx::query_as("SELECT * FROM dev_draft_claims WHERE account_id = ? AND canonical_url = ?")
            .bind(review.account_id)
            .bind(review.canonical_url)
            .fetch_optional(pool)
            .await?,
    )
}

async fn execute(
    pool: &SqlitePool,
    api: &impl Transport,
    token: &str,
    review: &DevDraftReview<'_>,
    digest: &str,
    mode: DevDraftMode,
) -> DevResult<DevDraftOutcome> {
    execute_approved(
        pool,
        api,
        token,
        review,
        DevApproval::standalone(digest),
        mode,
    )
    .await
}

async fn execute_approved(
    pool: &SqlitePool,
    api: &impl Transport,
    token: &str,
    review: &DevDraftReview<'_>,
    approval: DevApproval<'_>,
    mode: DevDraftMode,
) -> DevResult<DevDraftOutcome> {
    let digest = approval.digest;
    let claim = draft_claim(pool, review).await?;
    let (draft_id, confirmed_at) = if let Some(claim) = claim {
        if !claim.matches(digest, approval.delivery_content) {
            return Err(Error::DevDraftHeld);
        }
        let id = claim.native_id.ok_or(Error::DevDraftUnknown)?;
        if let Some(at) = claim.confirmed_at {
            (id, at)
        } else {
            authenticate(api, token, review.account_id).await?;
            let at = confirm(pool, api, token, review, id).await?;
            (id, at)
        }
    } else {
        if mode == DevDraftMode::Reconcile {
            return Err(Error::NotFound);
        }
        authenticate(api, token, review.account_id).await?;
        let request = build_request(
            Some(token),
            Method::POST,
            ARTICLES,
            Some(&review.payload(false)),
        )?;
        approval.check_window()?;
        // Committed before dispatch. Under a race only the inserting caller
        // can send, and a crash or ambiguous result never releases the claim.
        let inserted = sqlx::query(
            "INSERT INTO dev_draft_claims
                (account_id, canonical_url, review_sha256, delivery_content_sha256)
             VALUES (?, ?, ?, ?) ON CONFLICT (account_id, canonical_url) DO NOTHING",
        )
        .bind(review.account_id)
        .bind(review.canonical_url)
        .bind(digest)
        .bind(approval.delivery_content)
        .execute(pool)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(Error::DevDraftUnknown);
        }
        if let Err(error) = approval.check_window() {
            // Only the caller that inserted this claim can reach here, and
            // it has not handed the request to transport.
            sqlx::query(
                "DELETE FROM dev_draft_claims
                 WHERE account_id = ? AND canonical_url = ? AND review_sha256 = ?
                   AND delivery_content_sha256 IS ?
                   AND native_id IS NULL AND confirmed_at IS NULL",
            )
            .bind(review.account_id)
            .bind(review.canonical_url)
            .bind(digest)
            .bind(approval.delivery_content)
            .execute(pool)
            .await?;
            return Err(error);
        }
        let article = send_request(api, request, StatusCode::CREATED)
            .await
            .map_err(|_| Error::DevDraftUnknown)?;
        let id = review.creation_id(&article).ok_or(Error::DevDraftUnknown)?;
        let receipt = sqlx::query(
            "UPDATE dev_draft_claims SET native_id = ?
             WHERE account_id = ? AND canonical_url = ? AND review_sha256 = ?
               AND NOT EXISTS (SELECT 1 FROM dev_draft_claims WHERE native_id = ?)",
        )
        .bind(id)
        .bind(review.account_id)
        .bind(review.canonical_url)
        .bind(digest)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|_| Error::DevDraftUnknown)?;
        if receipt.rows_affected() != 1 {
            return Err(Error::DevDraftUnknown);
        }
        let at = confirm(pool, api, token, review, id).await?;
        (id, at)
    };
    Ok(DevDraftOutcome::DraftCreated {
        account_id: review.account_id,
        draft_id,
        version: review.version,
        review_sha256: digest.into(),
        disclosure_at_creation: review.disclosure,
        native_disclosure_at_creation: review.disclosure.native(),
        confirmed_unpublished_at: confirmed_at,
    })
}

async fn confirm(
    pool: &SqlitePool,
    api: &impl Transport,
    token: &str,
    review: &DevDraftReview<'_>,
    id: i64,
) -> DevResult<String> {
    let articles = request(
        api,
        Some(token),
        Method::GET,
        UNPUBLISHED,
        None,
        StatusCode::OK,
    )
    .await
    .map_err(|_| Error::DevDraftUnknown)?;
    let mut matching = articles
        .as_array()
        .ok_or(Error::DevDraftUnknown)?
        .iter()
        .filter(|article| article["id"].as_i64() == Some(id));
    if !matching
        .next()
        .is_some_and(|row| review.matches_unpublished(row))
        || matching.next().is_some()
    {
        return Err(Error::DevDraftUnknown);
    }

    sqlx::query_scalar(
        "UPDATE dev_draft_claims SET confirmed_at = COALESCE(confirmed_at, ?)
         WHERE account_id = ? AND canonical_url = ? RETURNING confirmed_at",
    )
    .bind(credentials::timestamp(time::OffsetDateTime::now_utc()))
    .bind(review.account_id)
    .bind(review.canonical_url)
    .fetch_one(pool)
    .await
    .map_err(|_| Error::DevDraftUnknown)
}

fn live() -> DevResult<Client> {
    provider_client(Client::builder())
        .build()
        .map_err(|_| Error::ProviderUnavailable)
}

pub(crate) async fn verify_owner(account_id: i64, token: &str) -> DevResult<()> {
    authenticate(&live()?, token, account_id).await
}

/// A DEV key and the identity returned by DEV for that key.
pub struct VerifiedDevKey<'a> {
    pub(crate) account_id: i64,
    pub(crate) token: &'a str,
    username: String,
}

impl<'a> VerifiedDevKey<'a> {
    pub async fn verify(
        token: &'a str,
        expected_account_id: Option<i64>,
        expected_username: Option<&str>,
    ) -> DevResult<Self> {
        Self::verify_with(&live()?, token, expected_account_id, expected_username).await
    }

    async fn verify_with(
        api: &impl Transport,
        token: &'a str,
        expected_account_id: Option<i64>,
        expected_username: Option<&str>,
    ) -> DevResult<Self> {
        if !credentials::valid_dev_token(token) || expected_account_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid);
        }
        let account = owner_account(api, token).await?;
        let account_id = account["id"]
            .as_i64()
            .filter(|id| *id > 0)
            .ok_or(Error::ProviderUnavailable)?;
        if expected_account_id.is_some_and(|id| id != account_id) {
            return Err(Error::Target);
        }
        let username = account["username"]
            .as_str()
            .filter(|username| credentials::valid_dev_username(username, token))
            .ok_or(Error::ProviderUnavailable)?;
        if expected_username.is_some_and(|expected| expected != username) {
            return Err(Error::Target);
        }
        Ok(Self {
            account_id,
            token,
            username: username.to_owned(),
        })
    }

    pub fn username(&self) -> &str {
        &self.username
    }
}

async fn authenticate(api: &impl Transport, token: &str, account_id: i64) -> DevResult<()> {
    let account = owner_account(api, token).await?;
    if account["id"].as_i64() != Some(account_id) {
        return Err(Error::Target);
    }
    Ok(())
}

async fn owner_account(api: &impl Transport, token: &str) -> DevResult<Value> {
    request(api, Some(token), Method::GET, ME, None, StatusCode::OK).await
}

trait Transport {
    async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)>;
}

impl Transport for Client {
    async fn send(&self, request: Request) -> DevResult<(StatusCode, Value)> {
        let is_html = request
            .headers()
            .get("accept")
            .is_some_and(|accept| accept == "text/html");
        let response = self
            .execute(request)
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        let status = response.status();
        if is_html || !status.is_success() {
            return Ok((status, Value::Null));
        }
        let bytes = bounded_body(response, 8 * 1024 * 1024)
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        let document = serde_json::from_slice(&bytes).map_err(|_| Error::ProviderUnavailable)?;
        Ok((status, document))
    }
}

async fn request(
    api: &impl Transport,
    token: Option<&str>,
    method: Method,
    endpoint: &str,
    payload: Option<&Value>,
    expected_status: StatusCode,
) -> DevResult<Value> {
    let request = build_request(token, method, endpoint, payload)?;
    send_request(api, request, expected_status).await
}

fn build_request(
    token: Option<&str>,
    method: Method,
    endpoint: &str,
    payload: Option<&Value>,
) -> DevResult<Request> {
    let mut request = Request::new(method, Url::parse(endpoint).expect("fixed DEV endpoint"));
    if let Some(token) = token {
        let mut key = HeaderValue::from_str(token).map_err(|_| Error::Invalid)?;
        key.set_sensitive(true);
        request.headers_mut().insert("api-key", key);
    }
    if request.method() == Method::GET {
        request
            .headers_mut()
            .insert("cache-control", HeaderValue::from_static("no-cache"));
    }
    request.headers_mut().insert(
        "accept",
        HeaderValue::from_static("application/vnd.forem.api-v1+json"),
    );
    if let Some(payload) = payload {
        request
            .headers_mut()
            .insert("content-type", HeaderValue::from_static("application/json"));
        *request.body_mut() = Some(
            serde_json::to_vec(payload)
                .map_err(|_| Error::Invalid)?
                .into(),
        );
    }
    Ok(request)
}

async fn send_request(
    api: &impl Transport,
    request: Request,
    expected_status: StatusCode,
) -> DevResult<Value> {
    let (status, document) = api.send(request).await?;
    if status != expected_status {
        check_status(status)?;
        return Err(Error::ProviderUnavailable);
    }
    Ok(document)
}

async fn web_article_absent(api: &impl Transport, url: &str) -> bool {
    let mut request = Request::new(
        Method::GET,
        Url::parse(url).expect("validated DEV article URL"),
    );
    request
        .headers_mut()
        .insert("accept", HeaderValue::from_static("text/html"));
    request
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-cache"));
    api.send(request)
        .await
        .is_ok_and(|(status, _)| status == StatusCode::NOT_FOUND)
}

#[cfg(test)]
mod tests;
