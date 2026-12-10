//! Single-use, passkey-approved X Article publication.
mod approval;
mod claim;

use self::{
    approval::{Destination, Handoff, check_draft, valid_request_id},
    claim::{Claim, Record, State},
};
use super::{
    X,
    articles::{ArticleWrites, RejectionPolicy},
};
use crate::credentials::{self, Payload, Provider};
use crate::owner_assertion::{OwnerKey, WebAuthnConfig};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use zeroize::Zeroizing;

/// Maximum local signed handoff envelope size, including base64 encoded body data.
const MAX_HANDOFF_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("APPROVAL_INVALID")]
    ApprovalInvalid,
    #[error("BINDING_MISMATCH")]
    BindingMismatch,
    #[error("APPROVAL_EXPIRED")]
    ApprovalExpired,
    #[error("ALREADY_CLAIMED")]
    AlreadyClaimed,
    #[error("PUBLISH_FAILED")]
    PublishFailed,
    #[error("PUBLISH_UNCERTAIN")]
    PublishUncertain,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    destination: Destination,
    webauthn: WebAuthnConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberFile<'a> {
    credential_id: String,
    #[serde(borrow)]
    member: &'a RawValue,
}

pub struct Publisher {
    x: X,
    destination: Destination,
    owner_key: OwnerKey,
    member_id: String,
    member: Payload,
    state_dir: PathBuf,
}

impl Publisher {
    /// Load independent owner trust and the provisioned X member credential.
    pub fn from_files(config: &Path, member: &Path, state_dir: &Path) -> Result<Self, Error> {
        let mut config = open_regular(config).map_err(|_| Error::PublishFailed)?;
        let metadata = config.metadata().map_err(|_| Error::PublishFailed)?;
        if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
            return Err(Error::PublishFailed);
        }
        let config = serde_json::from_reader(&mut config).map_err(|_| Error::PublishFailed)?;
        let mut member_bytes = Zeroizing::new(Vec::new());
        open_regular(member)
            .and_then(|mut file| file.read_to_end(&mut member_bytes))
            .map_err(|_| Error::PublishFailed)?;
        let selected: MemberFile<'_> =
            serde_json::from_slice(&member_bytes).map_err(|_| Error::PublishFailed)?;
        let member = Payload::parse(Provider::X, selected.member.get().as_bytes())
            .map_err(|_| Error::PublishFailed)?;
        Self::new(
            X::live().map_err(|_| Error::PublishFailed)?,
            config,
            selected.credential_id,
            member,
            state_dir.to_owned(),
        )
    }

    fn new(
        x: X,
        config: Config,
        member_id: String,
        member: Payload,
        state_dir: PathBuf,
    ) -> Result<Self, Error> {
        if !config.destination.valid()
            || !credentials::crypto::valid_id(&member_id)
            || !matches!(member, Payload::XMember { .. })
        {
            return Err(Error::PublishFailed);
        }
        member.validate().map_err(|_| Error::PublishFailed)?;
        Ok(Self {
            x,
            destination: config.destination,
            owner_key: OwnerKey::new(config.webauthn).map_err(|_| Error::PublishFailed)?,
            member_id,
            member,
            state_dir,
        })
    }

    pub async fn publish(&self, handoff_path: &Path) -> Result<String, Error> {
        self.publish_with_clock(handoff_path, || {
            time::OffsetDateTime::now_utc().unix_timestamp()
        })
        .await
    }

    /// Inspect a private claim after a publisher stops. Unfinished claims are uncertain.
    pub fn claim_outcome(&self, request_id: &str) -> Result<(), Error> {
        if !valid_request_id(request_id) {
            return Err(Error::ApprovalInvalid);
        }
        Claim::outcome(&self.state_dir, request_id)
    }

    async fn publish_with_clock(
        &self,
        handoff_path: &Path,
        now: impl FnOnce() -> i64,
    ) -> Result<String, Error> {
        let file = open_regular(handoff_path).map_err(|_| Error::ApprovalInvalid)?;
        if file.metadata().map_err(|_| Error::ApprovalInvalid)?.len() > MAX_HANDOFF_BYTES {
            return Err(Error::ApprovalInvalid);
        }
        let mut bytes = Vec::new();
        file.take(MAX_HANDOFF_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::ApprovalInvalid)?;
        if bytes.len() as u64 > MAX_HANDOFF_BYTES {
            return Err(Error::ApprovalInvalid);
        }
        let filename_id = handoff_path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".json"))
            .ok_or(Error::ApprovalInvalid)?;
        let handoff = Handoff::parse(&bytes, filename_id)?;
        let body = handoff.verify(&self.owner_key)?;

        let Payload::XMember {
            access_token,
            refresh_token,
            user_id,
            ..
        } = &self.member
        else {
            return Err(Error::PublishFailed);
        };
        let approval = handoff.approval;
        if !approval.binds(&body, &self.destination)
            || self.destination.api_base != self.x.api_base.as_str()
            || self.destination.credential_id != self.member_id
            || self.destination.account != *user_id
        {
            return Err(Error::BindingMismatch);
        }
        check_draft(&body)?;
        if now() >= approval.expires_at as i64 {
            return Err(Error::ApprovalExpired);
        }

        let mut record = Record {
            state: State::InProgress,
            draft_id: None,
            post_id: None,
        };
        let claim = Claim::acquire(&self.state_dir, &approval.request_id, &record)?;
        let writes = ArticleWrites::new(&self.x, access_token, refresh_token);
        let result = publish_article(&claim, &mut record, &writes, body).await;
        record.state = match result {
            Ok(()) => State::Succeeded,
            Err(Error::PublishFailed) => State::Failed,
            Err(_) => State::Uncertain,
        };
        if claim.save(&record).is_err() {
            record.state = State::Uncertain;
            let _ = claim.save(&record);
            return Err(Error::PublishUncertain);
        }
        result?;
        let post_id = record
            .post_id
            .expect("successful Article publication has a validated post ID");
        Ok(format!("https://x.com/i/web/status/{post_id}"))
    }
}

async fn publish_article(
    claim: &Claim,
    record: &mut Record,
    writes: &ArticleWrites<'_>,
    body: Vec<u8>,
) -> Result<(), Error> {
    let draft_id = writes
        .draft(body, RejectionPolicy::RequireProviderError)
        .await
        .map_err(write_error)?;
    record.draft_id = Some(draft_id.clone());
    claim.save(record).map_err(|_| Error::PublishUncertain)?;
    let post_id = writes
        .publish(&draft_id, RejectionPolicy::RequireProviderError)
        .await
        .map_err(write_error)?;
    record.post_id = Some(post_id);
    Ok(())
}

fn write_error(error: credentials::Error) -> Error {
    match error {
        credentials::Error::ProviderUnavailable => Error::PublishFailed,
        _ => Error::PublishUncertain,
    }
}

fn open_regular(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    Ok(file)
}

#[cfg(test)]
mod tests;
