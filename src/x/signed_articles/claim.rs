use super::{Error, open_regular};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    InProgress,
    Succeeded,
    Failed,
    Uncertain,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Record {
    pub(super) state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) draft_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) post_id: Option<String>,
}

pub(super) struct Claim {
    directory: File,
    path: PathBuf,
}

impl Claim {
    pub(super) fn acquire(root: &Path, id: &str, record: &Record) -> Result<Self, Error> {
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(root)
            .map_err(|_| Error::PublishFailed)?;
        let mode = directory
            .metadata()
            .map_err(|_| Error::PublishFailed)?
            .permissions()
            .mode();
        if mode & 0o777 != 0o700 {
            return Err(Error::PublishFailed);
        }
        let path = claim_path(root, id);
        let file = match private_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(Error::AlreadyClaimed);
            }
            Err(_) => return Err(Error::PublishFailed),
        };
        write_record(file, record)
            .and_then(|()| directory.sync_all())
            .map_err(|_| Error::PublishFailed)?;
        Ok(Self { directory, path })
    }

    pub(super) fn save(&self, record: &Record) -> io::Result<()> {
        // A partial update must leave the last durable record intact.
        let temporary = self.path.with_extension("tmp");
        let file = private_new(&temporary)?;
        let result = write_record(file, record).and_then(|()| fs::rename(&temporary, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result.and_then(|()| self.directory.sync_all())
    }

    pub(super) fn outcome(root: &Path, id: &str) -> Result<(), Error> {
        let file = open_regular(&claim_path(root, id)).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::PublishFailed
            } else {
                Error::PublishUncertain
            }
        })?;
        let record: Record = serde_json::from_reader(file).map_err(|_| Error::PublishUncertain)?;
        match record.state {
            State::Succeeded => Ok(()),
            State::Failed => Err(Error::PublishFailed),
            State::InProgress | State::Uncertain => Err(Error::PublishUncertain),
        }
    }
}

fn claim_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.json"))
}

fn private_new(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

fn write_record(mut file: File, record: &Record) -> io::Result<()> {
    let bytes = serde_json::to_vec(record)?;
    file.write_all(&bytes)?;
    file.sync_all()
}
