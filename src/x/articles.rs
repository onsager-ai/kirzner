use super::{Data, X, valid_id, write_json};
use crate::credentials::{Actor, Error, Payload, Store, TargetAction, crypto};
use reqwest::header::CONTENT_TYPE;
use serde::{Deserialize, Serialize};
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
        #[derive(Deserialize)]
        struct Draft {
            id: String,
        }

        #[derive(Deserialize)]
        struct Published {
            post_id: String,
        }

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
                    let validate_id = |id: &str| {
                        if id.len() <= 19
                            && valid_id(id)
                            && !id.contains(access_token.as_str())
                            && !id.contains(refresh_token.as_str())
                        {
                            Ok(())
                        } else {
                            Err(Error::XPublishUnknown)
                        }
                    };
                    let post =
                        |path: &str| self.client.post(self.url(path)).bearer_auth(access_token);
                    let request = post("2/articles/draft")
                        .header(CONTENT_TYPE, "application/json")
                        .body(body);
                    let Data { data: Draft { id } } = write_json(request).await?;
                    validate_id(&id)?;
                    let request = post(&format!("2/articles/{id}/publish"));
                    confirmed_article_id = Some(id);

                    let Data {
                        data: Published { post_id },
                    } = write_json(request).await?;
                    validate_id(&post_id)?;
                    confirmed_post_id = Some(post_id);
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
        let mut hash = Sha256::new();
        hash.update(b"kirzner.x.article.v1\0");
        hash.update(self.api_base.as_str().as_bytes());
        hash.update(b"\0");
        hash.update(credential_id.as_bytes());
        hash.update(b"\0");
        hash.update(&body);
        Ok((body, format!("{:x}", hash.finalize())))
    }
}
