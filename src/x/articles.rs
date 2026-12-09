use super::{Data, X, valid_id, write_json};
use crate::credentials::{Actor, Error, Payload, Store, TargetAction, crypto};
use reqwest::{RequestBuilder, header::CONTENT_TYPE};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub struct Article {
    pub title: String,
    pub content_state: DraftContent,
    /// ID of an image already uploaded to X with the `tweet_image` category.
    pub cover_media_id: Option<String>,
}

/// X's DraftJS blocks and entities, supplied in the provider's wire format.
#[derive(Serialize)]
pub struct DraftContent {
    pub blocks: Vec<Value>,
    pub entities: Vec<Value>,
}

#[derive(Debug, Serialize)]
pub struct ArticleReceipt {
    pub article_id: String,
    pub post_id: String,
    pub approval_hash: String,
}

#[derive(Debug)]
pub struct ArticlePublishError {
    pub source: Error,
    pub confirmed_article_id: Option<String>,
    pub confirmed_post_id: Option<String>,
}

impl std::fmt::Display for ArticlePublishError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.confirmed_article_id, &self.confirmed_post_id) {
            (Some(article), Some(post)) => {
                write!(
                    formatter,
                    "X confirmed article {article} as post {post}, but local completion failed"
                )
            }
            (Some(article), None) => write!(
                formatter,
                "{0}. Confirmed X article draft: {article}",
                self.source
            ),
            _ if self.source == Error::XPublishUnknown => {
                write!(
                    formatter,
                    "X article draft creation outcome is unknown. Check X before trying again"
                )
            }
            _ => write!(formatter, "{}", self.source),
        }
    }
}

impl std::error::Error for ArticlePublishError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

impl From<Error> for ArticlePublishError {
    fn from(source: Error) -> Self {
        Self {
            source,
            confirmed_article_id: None,
            confirmed_post_id: None,
        }
    }
}

impl X {
    /// Hash the exact draft JSON for the selected X origin and member credential.
    pub fn article_approval_hash(
        &self,
        credential_id: &str,
        article: &Article,
    ) -> Result<String, Error> {
        self.prepare_article(credential_id, article)
            .map(|(_, hash)| hash)
    }

    /// Create and publish an explicitly approved article, returning the X identifiers.
    pub async fn publish_article(
        &self,
        store: &Store,
        actor: &Actor,
        credential_id: &str,
        article: &Article,
        approved_hash: &str,
    ) -> Result<ArticleReceipt, ArticlePublishError> {
        let (body, hash) = self.prepare_article(credential_id, article)?;
        if hash != approved_hash {
            return Err(Error::XApprovalMismatch.into());
        }
        let mut confirmed_article_id = None;
        let mut confirmed_post_id = None;
        let result = store
            .use_x_member(
                self,
                actor,
                credential_id,
                TargetAction::PublishPost,
                async |member| {
                    let Payload::XMember {
                        access_token,
                        refresh_token,
                        ..
                    } = member
                    else {
                        return Err(Error::Target);
                    };
                    let writes = ArticleWrites::new(self, access_token, refresh_token);
                    let id = writes.draft(body, RejectionPolicy::Legacy).await?;
                    confirmed_article_id = Some(id.clone());
                    confirmed_post_id = Some(writes.publish(&id, RejectionPolicy::Legacy).await?);
                    Ok(())
                },
            )
            .await;
        match result {
            Ok(()) => Ok(ArticleReceipt {
                article_id: confirmed_article_id.expect("confirmed draft on successful publish"),
                post_id: confirmed_post_id.expect("confirmed post on successful publish"),
                approval_hash: hash,
            }),
            Err(source) => Err(ArticlePublishError {
                source,
                confirmed_article_id,
                confirmed_post_id,
            }),
        }
    }

    fn prepare_article(
        &self,
        credential_id: &str,
        article: &Article,
    ) -> Result<(Vec<u8>, String), Error> {
        if !crypto::valid_id(credential_id)
            || article.title.trim().is_empty()
            || article.content_state.blocks.is_empty()
            || !article.cover_media_id.as_deref().is_none_or(valid_id)
        {
            return Err(Error::Invalid);
        }
        let mut payload = json!({
            "title": article.title,
            "content_state": article.content_state,
        });
        if let Some(id) = &article.cover_media_id {
            payload["cover_media"] = json!({ "media_category": "tweet_image", "media_id": id });
        }
        let body = serde_json::to_vec(&payload).map_err(|_| Error::Invalid)?;
        let hash = article_hash(self.api_base.as_str(), credential_id, &body);
        Ok((body, hash))
    }
}

pub(super) fn article_hash(api_base: &str, credential_id: &str, body: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"kirzner.x.article.v1\0");
    hash.update(api_base.as_bytes());
    hash.update(b"\0");
    hash.update(credential_id.as_bytes());
    hash.update(b"\0");
    hash.update(body);
    format!("{:x}", hash.finalize())
}

pub(super) enum RejectionPolicy {
    Legacy,
    #[cfg(unix)]
    RequireProviderError,
}

pub(super) struct ArticleWrites<'a> {
    x: &'a X,
    access_token: &'a str,
    refresh_token: &'a str,
}

impl<'a> ArticleWrites<'a> {
    pub(super) fn new(x: &'a X, access_token: &'a str, refresh_token: &'a str) -> Self {
        Self {
            x,
            access_token,
            refresh_token,
        }
    }

    pub(super) async fn draft(
        &self,
        body: Vec<u8>,
        policy: RejectionPolicy,
    ) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Draft {
            id: String,
        }
        let request = self
            .post("2/articles/draft")
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        let Data { data: Draft { id } } = policy.send(request).await?;
        self.validate_id(id)
    }

    pub(super) async fn publish(
        &self,
        draft_id: &str,
        policy: RejectionPolicy,
    ) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Published {
            post_id: String,
        }
        let request = self.post(&format!("2/articles/{draft_id}/publish"));
        let Data {
            data: Published { post_id },
        } = policy.send(request).await?;
        self.validate_id(post_id)
    }

    fn post(&self, path: &str) -> RequestBuilder {
        self.x
            .client
            .post(self.x.url(path))
            .bearer_auth(self.access_token)
    }

    fn validate_id(&self, id: String) -> Result<String, Error> {
        if id.len() <= 19
            && valid_id(&id)
            && !id.contains(self.access_token)
            && !id.contains(self.refresh_token)
        {
            Ok(id)
        } else {
            Err(Error::XPublishUnknown)
        }
    }
}

impl RejectionPolicy {
    async fn send<T: DeserializeOwned>(self, request: RequestBuilder) -> Result<T, Error> {
        match self {
            Self::Legacy => write_json(request).await,
            #[cfg(unix)]
            Self::RequireProviderError => {
                let response = request.send().await.map_err(|_| Error::XPublishUnknown)?;
                let status = response.status();
                if status.is_success() {
                    return super::response_json(response, 64 * 1024)
                        .await
                        .map_err(|_| Error::XPublishUnknown);
                }
                if status.is_client_error() {
                    let body: Value = super::response_json(response, 64 * 1024)
                        .await
                        .map_err(|_| Error::XPublishUnknown)?;
                    if provider_error(&body) {
                        return Err(Error::ProviderUnavailable);
                    }
                }
                Err(Error::XPublishUnknown)
            }
        }
    }
}

#[cfg(unix)]
fn provider_error(body: &Value) -> bool {
    let problem = |value: &Value| {
        ["title", "detail", "message"].iter().any(|field| {
            value
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty())
        })
    };
    problem(body)
        || body
            .get("errors")
            .and_then(Value::as_array)
            .is_some_and(|errors| !errors.is_empty() && errors.iter().all(problem))
}
