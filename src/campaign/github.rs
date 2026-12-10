// Portions ported from ArtiPub, Copyright (c) 2019 Crawlab Team.
// Licensed under the BSD-3-Clause License; see THIRD_PARTY_NOTICES.md.
use super::{
    ReleaseBodyUpdateIntent, ReleaseIntent, bounded_body, format::valid_hex, provider_client,
};
use percent_encoding::percent_decode_str;
use reqwest::{Client, ClientBuilder, Method, Response, StatusCode, header};
use serde::Deserialize;
use serde_json::json;
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

const READ_ERROR: &str = "GitHub release lookup could not be verified";
const PREFLIGHT_ERROR: &str = "GitHub account or tag could not be verified";

#[derive(Deserialize)]
struct Actor {
    login: String,
}

#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    name: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    author: Actor,
    html_url: String,
}

impl Release {
    fn matches_public_tag(&self, repo: &str, tag: &str) -> bool {
        let prefix = format!("/{repo}/releases/tag/");
        let Ok(url) = Url::parse(&self.html_url) else {
            return false;
        };
        let Ok(path) = percent_decode_str(url.path()).decode_utf8() else {
            return false;
        };
        self.id != 0
            && self.tag_name == tag
            && !self.draft
            && self
                .published_at
                .as_deref()
                .is_some_and(|stamp| OffsetDateTime::parse(stamp, &Rfc3339).is_ok())
            && url.origin().ascii_serialization() == "https://github.com"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && path
                .get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
            && path.get(prefix.len()..) == Some(tag)
    }

    fn receipt(self) -> Lookup {
        Lookup::Found {
            id: self.id.to_string(),
            url: self.html_url,
        }
    }

    fn matches_update_target(&self, intent: &ReleaseBodyUpdateIntent) -> bool {
        self.id == intent.release_body_update.release_id
            && self.matches_public_tag(&intent.repo, &intent.tag)
    }
}

pub(super) enum Lookup {
    Found { id: String, url: String },
    Absent,
    Blocked(String),
}

pub struct GitHubReleases {
    client: Client,
    token: Option<String>,
    release_update_token: Option<Zeroizing<String>>,
    release_update_only: bool,
}

impl Drop for GitHubReleases {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

impl GitHubReleases {
    pub fn new(builder: ClientBuilder, token: Option<String>) -> Result<Self, String> {
        Ok(Self {
            client: provider_client(builder)
                .build()
                .map_err(|_| "Could not configure GitHub HTTPS client")?,
            token,
            release_update_token: None,
            release_update_only: false,
        })
    }

    pub fn from_env() -> Result<Self, String> {
        Self::new(Client::builder(), std::env::var("GITHUB_TOKEN").ok())
    }

    pub fn for_release_update_token_file(path: &Path) -> Result<Self, String> {
        Self::new(Client::builder(), None)?.with_release_update_token_file(path)
    }

    /// Load a token file delivered by the owner-approved isolated service.
    pub fn with_release_update_token_file(mut self, path: &Path) -> Result<Self, String> {
        #[cfg(not(unix))]
        {
            let _ = (&mut self, path);
            Err("GitHub release body updates require Unix credential file ownership checks".into())
        }
        #[cfg(unix)]
        {
            let invalid = || {
                "The GitHub release update token file must contain a token and be a private regular file owned by the current user"
                    .to_owned()
            };
            let bytes = crate::credentials::read_private_file(path).ok_or_else(invalid)?;
            let token = std::str::from_utf8(&bytes)
                .map_err(|_| invalid())?
                .trim_end_matches(['\r', '\n']);
            if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err(invalid());
            }
            self.release_update_token = Some(Zeroizing::new(token.to_owned()));
            self.release_update_only = true;
            Ok(self)
        }
    }

    pub(super) fn release_update_only(&self) -> bool {
        self.release_update_only
    }

    pub(super) fn release_update_token(&self) -> Result<&str, String> {
        self.release_update_token
            .as_ref()
            .map(|token| token.as_str())
            .ok_or_else(|| {
                "GitHub release body updates require --github-update-token-file from the approved isolated service"
                    .into()
            })
    }

    pub(crate) fn stored(token: &str) -> Result<Self, crate::credentials::Error> {
        Self::new(Client::builder(), Some(token.into()))
            .map_err(|_| crate::credentials::Error::ProviderUnavailable)
    }

    pub(crate) async fn verify_credential(&self) -> Result<String, crate::credentials::Error> {
        use crate::credentials::Error;
        let response = self
            .request(Method::GET, Self::url(&["user"]), self.token.as_deref())
            .send()
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        crate::credentials::providers::check_status(response.status())?;
        let actor: Actor = read(response, 1024 * 1024)
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        let login = actor.login.to_ascii_lowercase();
        if login.is_empty()
            || login.len() > 39
            || !login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(Error::ProviderUnavailable);
        }
        Ok(login)
    }

    fn url(segments: &[&str]) -> Url {
        let mut url = Url::parse("https://api.github.com/").expect("static API origin");
        url.path_segments_mut().expect("HTTPS URL").extend(segments);
        url
    }

    fn repo_url(repo: &str, suffix: &[&str]) -> Url {
        let (owner, repo) = repo.split_once('/').expect("validated repository");
        let mut url = Self::url(&["repos", owner, repo]);
        url.path_segments_mut().expect("HTTPS URL").extend(suffix);
        url
    }

    fn request(&self, method: Method, url: Url, token: Option<&str>) -> reqwest::RequestBuilder {
        let request = self
            .client
            .request(method, url)
            .header(header::ACCEPT, "application/vnd.github+json")
            .header(header::USER_AGENT, "kirzner")
            .header("X-GitHub-Api-Version", "2022-11-28");
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    pub(super) async fn lookup(&self, intent: &ReleaseIntent) -> Lookup {
        match self.lookup_release(intent).await {
            Ok(result) => result,
            Err(reason) => Lookup::Blocked(reason),
        }
    }

    async fn release_at_tag(&self, repo: &str, tag: &str) -> Result<Option<Release>, String> {
        let response = self
            .request(
                Method::GET,
                Self::repo_url(repo, &["releases", "tags", tag]),
                None,
            )
            .header(header::CACHE_CONTROL, "no-cache")
            .send()
            .await
            .map_err(|_| READ_ERROR)?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(format!(
                "GitHub release lookup returned HTTP {}",
                response.status().as_u16()
            ));
        }
        read(response, 1024 * 1024)
            .await
            .map(Some)
            .map_err(|_| READ_ERROR.into())
    }

    async fn lookup_release(&self, intent: &ReleaseIntent) -> Result<Lookup, String> {
        let Some(release) = self.release_at_tag(&intent.repo, &intent.tag).await? else {
            return Ok(Lookup::Absent);
        };
        if !release.matches_public_tag(&intent.repo, &intent.tag)
            || release.name.as_deref() != Some(intent.title.as_str())
            || release.body.as_deref() != Some(intent.body.as_str())
            || release.prerelease
            || !release.author.login.eq_ignore_ascii_case(&intent.account)
        {
            return Err("The release at this tag differs from the planned release".into());
        }
        self.verify_commit(&intent.repo, &intent.tag, intent.commit.as_deref())
            .await?;
        Ok(release.receipt())
    }

    async fn verify_commit(
        &self,
        repo: &str,
        tag: &str,
        commit: Option<&str>,
    ) -> Result<(), String> {
        if let Some(commit) = commit
            && self
                .tag_commit(repo, tag)
                .await
                .map_err(|_| READ_ERROR)?
                .as_deref()
                != Some(commit)
        {
            return Err("The tag does not point to the expected commit".into());
        }
        Ok(())
    }

    async fn tag_commit(&self, repo: &str, tag: &str) -> Result<Option<String>, ()> {
        #[derive(Deserialize)]
        struct Commit {
            sha: String,
        }
        let tag = format!("refs/tags/{tag}");
        let response = self
            .request(Method::GET, Self::repo_url(repo, &["commits", &tag]), None)
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Ok(None);
        }
        let commit: Commit = read(response, 1024 * 1024).await?;
        Ok(valid_hex(&commit.sha, 40).then_some(commit.sha))
    }

    async fn verify_account(&self, account: &str, token: &str) -> Result<(), String> {
        let response = self
            .request(Method::GET, Self::url(&["user"]), Some(token))
            .send()
            .await
            .map_err(|_| PREFLIGHT_ERROR)?;
        if !response.status().is_success() {
            return Err(format!(
                "GitHub account lookup returned HTTP {}",
                response.status().as_u16()
            ));
        }
        let actor: Actor = read(response, 1024 * 1024)
            .await
            .map_err(|_| PREFLIGHT_ERROR)?;
        if !actor.login.eq_ignore_ascii_case(account) {
            return Err("The GitHub token belongs to a different GitHub account".into());
        }
        Ok(())
    }

    pub(super) async fn preflight(&self, intent: &ReleaseIntent) -> Result<(), String> {
        let token = self
            .token
            .as_deref()
            .filter(|token| !token.is_empty())
            .ok_or("Set GITHUB_TOKEN for the approved GitHub account")?;
        self.verify_account(&intent.account, token).await?;
        let Some(commit) = self
            .tag_commit(&intent.repo, &intent.tag)
            .await
            .map_err(|_| PREFLIGHT_ERROR)?
        else {
            return Err("The tag must already resolve to a commit in the public repository".into());
        };
        if intent
            .commit
            .as_ref()
            .is_some_and(|expected| *expected != commit)
        {
            return Err("The tag does not point to the expected commit".into());
        }

        #[derive(Deserialize)]
        struct ListedRelease {
            tag_name: String,
            draft: bool,
        }
        for page in 1u64.. {
            let mut url = Self::repo_url(&intent.repo, &["releases"]);
            url.query_pairs_mut()
                .append_pair("per_page", "100")
                .append_pair("page", &page.to_string());
            let response = self
                .request(Method::GET, url, Some(token))
                .send()
                .await
                .map_err(|_| PREFLIGHT_ERROR)?;
            if !response.status().is_success() {
                return Err(format!(
                    "GitHub release list returned HTTP {}",
                    response.status().as_u16()
                ));
            }
            let next = response
                .headers()
                .get(header::LINK)
                .and_then(|link| link.to_str().ok())
                .is_some_and(|link| link.contains("rel=\"next\""));
            let releases: Vec<ListedRelease> = read(response, 16 * 1024 * 1024)
                .await
                .map_err(|_| PREFLIGHT_ERROR)?;
            if releases
                .iter()
                .any(|release| release.draft && release.tag_name == intent.tag)
            {
                return Err(
                    "A draft release already exists for this tag. Review it in GitHub.".into(),
                );
            }
            if !next {
                break;
            }
        }
        Ok(())
    }

    // Both an accepted receipt and an ambiguous write require public readback.
    pub(super) async fn create(&self, intent: &ReleaseIntent) -> Result<(), String> {
        let result = self
            .request(
                Method::POST,
                Self::repo_url(&intent.repo, &["releases"]),
                self.token.as_deref(),
            )
            .json(&json!({
                    "tag_name": intent.tag,
                    "name": intent.title,
                    "body": intent.body,
                    "draft": false,
                    "prerelease": false,
            }))
            .send()
            .await;
        if let Ok(response) = result
            && matches!(response.status().as_u16(), 400 | 401 | 403 | 404 | 429)
        {
            return Err(format!(
                "GitHub rejected release creation (HTTP {})",
                response.status().as_u16()
            ));
        }
        Ok(())
    }

    pub(super) async fn verify_update_target(
        &self,
        intent: &ReleaseBodyUpdateIntent,
        token: &str,
    ) -> Result<bool, String> {
        self.verify_account(&intent.account, token).await?;
        self.verify_commit(&intent.repo, &intent.tag, intent.commit.as_deref())
            .await?;
        Ok(self
            .release_at_tag(&intent.repo, &intent.tag)
            .await?
            .is_some_and(|release| {
                release.matches_update_target(intent)
                    && release.body == intent.release_body_update.expected_body
            }))
    }

    pub(super) async fn update_body(&self, intent: &ReleaseBodyUpdateIntent, token: &str) {
        let update = &intent.release_body_update;
        // The write response cannot settle the outcome. Always verify by public readback.
        let _ = self
            .request(
                Method::PATCH,
                Self::repo_url(&intent.repo, &["releases", &update.release_id.to_string()]),
                Some(token),
            )
            .json(&json!({"body": update.body}))
            .send()
            .await;
    }

    pub(super) async fn lookup_updated_body(&self, intent: &ReleaseBodyUpdateIntent) -> Lookup {
        let update = &intent.release_body_update;
        match self.release_at_tag(&intent.repo, &intent.tag).await {
            Ok(Some(release))
                if release.matches_update_target(intent)
                    && release.body.as_deref() == Some(update.body.as_str()) =>
            {
                match self
                    .verify_commit(&intent.repo, &intent.tag, intent.commit.as_deref())
                    .await
                {
                    Ok(()) => release.receipt(),
                    Err(reason) => Lookup::Blocked(reason),
                }
            }
            Ok(_) => Lookup::Blocked(
                "The approved release body could not be confirmed. Rerun to reconcile the update."
                    .into(),
            ),
            Err(reason) => Lookup::Blocked(reason),
        }
    }
}

async fn read<T: serde::de::DeserializeOwned>(response: Response, limit: usize) -> Result<T, ()> {
    let body = bounded_body(response, limit).await.map_err(|_| ())?;
    serde_json::from_slice(&body).map_err(|_| ())
}
