use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use kirzner::{
    BusinessStore,
    credentials::{
        Action, Actor, AuditFilter, Error, Payload,
        crypto::{Keys, MasterKey},
        providers::{Verification, VerifiedIdentity, Verifier},
    },
};
use sqlx::SqlitePool;
use std::{future::Future, path::PathBuf, pin::Pin, process::Command};

const OLD: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
const NEW: &str = "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f";
const BLUESKY_SECRET: &str = "synthetic-bluesky-password";
const GITHUB_SECRET: &str = "synthetic-github-token";

fn keys(current: &str, previous: Option<&str>) -> Keys {
    Keys::new(
        MasterKey::parse(current).unwrap(),
        previous.map(|key| MasterKey::parse(key).unwrap()),
    )
    .unwrap()
}

struct SyntheticVerifier;

impl Verifier for SyntheticVerifier {
    fn verify<'a>(
        &'a self,
        payload: &'a Payload,
    ) -> Pin<Box<dyn Future<Output = Result<Verification, Error>> + Send + 'a>> {
        Box::pin(async move {
            let identity = match payload {
                Payload::Bluesky { identifier, .. } => VerifiedIdentity::Bluesky {
                    handle: identifier.clone(),
                },
                Payload::GitHub { .. } => VerifiedIdentity::GitHub {
                    login: "octocat".into(),
                },
                _ => return Err(Error::Target),
            };
            Ok(Verification {
                identity,
                expires_at: None,
            })
        })
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let suffix = URL_SAFE_NO_PAD.encode(kirzner::credentials::crypto::random::<16>().unwrap());
        let dir = std::env::temp_dir().join(format!("kirzner-credential-rotation-{suffix}"));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn url(&self) -> String {
        format!("sqlite://{}", self.0.join("kirzner.sqlite3").display())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_cli(
    data_dir: &std::path::Path,
    current: &str,
    previous: Option<&str>,
) -> std::process::Output {
    let current_path = data_dir.join("current-key");
    write_key(&current_path, current);
    let mut command = Command::new(env!("CARGO_BIN_EXE_kirzner"));
    command
        .args(["credentials", "rotate-kek", "--master-key-file"])
        .arg(current_path)
        .env("KIRZNER_DATA_DIR", data_dir)
        .env("CREDENTIALS_DIRECTORY", data_dir.join("unused"));
    if let Some(previous) = previous {
        let previous_path = data_dir.join("previous-key");
        write_key(&previous_path, previous);
        command.arg("--master-key-previous-file").arg(previous_path);
    }
    command.output().unwrap()
}

fn write_key(path: &std::path::Path, key: &str) {
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    writeln!(options.open(path).unwrap(), "{key}").unwrap();
}

#[test]
fn cli_loads_systemd_credentials_and_fails_closed_without_a_key() {
    let scratch = Scratch::new();
    let credentials = scratch.0.join("systemd");
    std::fs::create_dir(&credentials).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_kirzner"));
    command
        .args(["credentials", "list"])
        .env("KIRZNER_DATA_DIR", &scratch.0)
        .env_remove("CREDENTIALS_DIRECTORY");
    let missing = command.output().unwrap();
    assert!(!missing.status.success());
    let missing_error = String::from_utf8_lossy(&missing.stderr);
    assert!(missing_error.contains("source is unavailable or unusable"));
    assert!(!missing_error.contains("KeySource"));
    assert!(!missing_error.contains("Error:"));
    assert!(!missing_error.contains(scratch.0.to_str().unwrap()));

    let current = credentials.join("kirzner-master-key");
    write_key(&current, "not-a-key");
    command.env("CREDENTIALS_DIRECTORY", &credentials);
    let malformed = command.output().unwrap();
    assert!(!malformed.status.success());
    let malformed_error = String::from_utf8_lossy(&malformed.stderr);
    assert!(malformed_error.contains("source is unavailable or unusable"));
    assert!(!malformed_error.contains("KeySource"));
    assert!(!malformed_error.contains("not-a-key"));
    assert!(!malformed_error.contains(current.to_str().unwrap()));

    write_key(&current, OLD);
    let configured = command.output().unwrap();
    assert!(
        configured.status.success(),
        "{}",
        String::from_utf8_lossy(&configured.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&configured.stdout).trim(), "[]");

    let previous = credentials.join("kirzner-master-key-previous");
    write_key(&previous, OLD);
    write_key(&current, NEW);
    assert!(command.output().unwrap().status.success());
    std::fs::remove_file(previous).unwrap();
    let mismatch = command.output().unwrap();
    assert!(!mismatch.status.success());
    let mismatch_error = String::from_utf8_lossy(&mismatch.stderr);
    assert!(mismatch_error.contains("does not match the selected workspace"));
    assert!(!mismatch_error.contains("KeyMismatch"));
    assert!(!mismatch_error.contains(NEW));
    assert!(!mismatch_error.contains(current.to_str().unwrap()));

    let database_file = scratch.0.join("not-a-directory");
    std::fs::write(&database_file, "synthetic").unwrap();
    command.env("KIRZNER_DATA_DIR", &database_file);
    let database_error = command.output().unwrap();
    assert!(!database_error.status.success());
    let database_error = String::from_utf8_lossy(&database_error.stderr);
    assert!(database_error.contains("Credential database operation failed"));
    assert!(!database_error.contains("KeyMismatch"));
    assert!(!database_error.contains(database_file.to_str().unwrap()));
}

#[tokio::test]
async fn cli_rotation_retires_old_kek_and_is_idempotent() {
    let scratch = Scratch::new();
    let business = BusinessStore::connect(&scratch.url()).await.unwrap();
    let database = business.credential_database();
    let old_store = database.open(keys(OLD, None)).await.unwrap();
    let actor = Actor::owner("rotation-drill").unwrap();
    let bluesky_payload = Payload::Bluesky {
        identifier: "example.bsky.social".into(),
        password: BLUESKY_SECRET.into(),
    };
    let github_payload = Payload::GitHub {
        token: GITHUB_SECRET.into(),
    };
    let verifier = SyntheticVerifier;
    let bluesky = old_store
        .create(
            &actor,
            &bluesky_payload,
            &verifier.verify(&bluesky_payload).await.unwrap(),
        )
        .await
        .unwrap();
    // A superseded version retains its creation-time AAD but no usable wrap.
    old_store
        .replace(
            &actor,
            &bluesky.id,
            1,
            &bluesky_payload,
            &verifier.verify(&bluesky_payload).await.unwrap(),
        )
        .await
        .unwrap();
    let github = old_store
        .create(
            &actor,
            &github_payload,
            &verifier.verify(&github_payload).await.unwrap(),
        )
        .await
        .unwrap();
    let revoked = old_store
        .create(
            &actor,
            &Payload::Bluesky {
                identifier: "revoked.bsky.social".into(),
                password: "synthetic-revoked-password".into(),
            },
            &verifier
                .verify(&Payload::Bluesky {
                    identifier: "revoked.bsky.social".into(),
                    password: "synthetic-revoked-password".into(),
                })
                .await
                .unwrap(),
        )
        .await
        .unwrap();
    old_store.revoke(&actor, &revoked.id).await.unwrap();

    let raw = SqlitePool::connect(&scratch.url()).await.unwrap();
    let initial_rows: Vec<(String, i32, Option<String>, String)> = sqlx::query_as(
        "SELECT credential_id, version, kek_id, payload_kek_id FROM credential_versions ORDER BY credential_id, version",
    )
    .fetch_all(&raw)
    .await
    .unwrap();
    assert_eq!(initial_rows.iter().filter(|row| row.2.is_some()).count(), 2);
    assert!(
        initial_rows
            .iter()
            .all(|row| row.3 == MasterKey::parse(OLD).unwrap().id())
    );

    let output = run_cli(&scratch.0, NEW, Some(OLD));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stdout.contains("rotation verified"));
    for secret in [BLUESKY_SECRET, GITHUB_SECRET, "synthetic-revoked-password"] {
        assert!(!stdout.contains(secret));
        assert!(!stderr.contains(secret));
    }

    let rows: Vec<(String, i32, Option<String>, String)> = sqlx::query_as(
        "SELECT credential_id, version, kek_id, payload_kek_id FROM credential_versions ORDER BY credential_id, version",
    )
    .fetch_all(&raw)
    .await
    .unwrap();
    let new_key = MasterKey::parse(NEW).unwrap();
    let new_id = new_key.id().to_owned();
    assert_eq!(rows.iter().filter(|row| row.2.is_some()).count(), 2);
    assert!(
        rows.iter()
            .filter(|row| row.2.is_some())
            .all(|row| row.2.as_deref() == Some(new_id.as_str()))
    );
    assert!(
        rows.iter()
            .all(|row| row.3 == MasterKey::parse(OLD).unwrap().id())
    );
    assert_eq!(rows.iter().filter(|row| row.2.is_none()).count(), 2);
    let raw_rows: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT payload_nonce, ciphertext, coalesce(wrapped_dek, X'') FROM credential_versions",
    )
    .fetch_all(&raw)
    .await
    .unwrap();
    let stored_bytes = raw_rows
        .into_iter()
        .flat_map(|(a, b, c)| a.into_iter().chain(b).chain(c))
        .collect::<Vec<_>>();
    for secret in [BLUESKY_SECRET, GITHUB_SECRET, "synthetic-revoked-password"] {
        assert!(
            !stored_bytes
                .windows(secret.len())
                .any(|window| window == secret.as_bytes())
        );
    }

    let fresh = database.open(keys(NEW, None)).await.unwrap();
    fresh
        .verify(&Actor::system(), &bluesky.id, &verifier)
        .await
        .unwrap();
    fresh
        .verify(&Actor::system(), &github.id, &verifier)
        .await
        .unwrap();
    fresh
        .use_bluesky(
            &Actor::system(),
            &bluesky.id,
            "example.bsky.social",
            async |_| Ok(()),
        )
        .await
        .unwrap();
    assert!(matches!(
        database.open(keys(OLD, None)).await,
        Err(Error::Key)
    ));

    let rotations = fresh
        .audit(AuditFilter {
            action: Some(Action::KekRotate),
            ..AuditFilter::default()
        })
        .await
        .unwrap();
    assert_eq!(rotations.events.len(), 1);
    assert_eq!(rotations.events[0].outcome, "ok");
    let audit_text = serde_json::to_string(&rotations.events).unwrap();
    for secret in [BLUESKY_SECRET, GITHUB_SECRET, "synthetic-revoked-password"] {
        assert!(!audit_text.contains(secret));
    }

    let before_second: Vec<(String, i32, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT credential_id, version, dek_nonce, wrapped_dek FROM credential_versions WHERE kek_id = ? ORDER BY credential_id, version",
    )
    .bind(&new_id)
    .fetch_all(&raw)
    .await
    .unwrap();
    let second = run_cli(&scratch.0, NEW, Some(OLD));
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_stdout = String::from_utf8(second.stdout).unwrap();
    let second_stderr = String::from_utf8(second.stderr).unwrap();
    for secret in [BLUESKY_SECRET, GITHUB_SECRET, "synthetic-revoked-password"] {
        assert!(!second_stdout.contains(secret));
        assert!(!second_stderr.contains(secret));
    }
    let after_second: Vec<(String, i32, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT credential_id, version, dek_nonce, wrapped_dek FROM credential_versions WHERE kek_id = ? ORDER BY credential_id, version",
    )
    .bind(&new_id)
    .fetch_all(&raw)
    .await
    .unwrap();
    assert_eq!(
        after_second, before_second,
        "second rotation must rewrap zero rows"
    );
    let rows_after_second: i64 =
        sqlx::query_scalar("SELECT count(*) FROM credential_versions WHERE kek_id = ?")
            .bind(new_id)
            .fetch_one(&raw)
            .await
            .unwrap();
    assert_eq!(rows_after_second, 2);
    let rotations_after_second = fresh
        .audit(AuditFilter {
            action: Some(Action::KekRotate),
            ..AuditFilter::default()
        })
        .await
        .unwrap();
    assert_eq!(
        rotations_after_second.events.len(),
        1,
        "idempotent rotation must not emit a second rotation event"
    );
}
