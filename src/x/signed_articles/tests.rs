use super::*;
use crate::campaign::provider_client;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::dns::{Name, Resolve, Resolving};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    net::Ipv4Addr,
    os::unix::fs::{DirBuilderExt, symlink},
    sync::Arc,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc::{self, UnboundedReceiver},
    task::JoinHandle,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
    },
};

const FIXTURE: &str = include_str!("../../../tests/fixtures/x-article-approval.json");
const REQUEST_ID: &str = "fixture-article-001";
const CREDENTIAL_ID: &str = "418f720a-4495-47a2-9037-926b549ba042";
const NOW: i64 = 1_893_455_999;

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "kirzner-x-article-{}-{}",
            std::process::id(),
            time::OffsetDateTime::now_utc().unix_timestamp_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path.join("claims"))
            .unwrap();
        Self(path)
    }

    fn claims(&self) -> PathBuf {
        self.0.join("claims")
    }

    fn handoff(&self, handoff: &Value) -> PathBuf {
        let id = handoff["approval"]["request_id"].as_str().unwrap();
        let path = self.0.join(format!("{id}.json"));
        fs::write(&path, serde_json::to_vec(handoff).unwrap()).unwrap();
        path
    }

    fn record(&self) -> Value {
        read_record(&self.claims().join(format!("{REQUEST_ID}.json")))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_record(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

struct LocalDnsOnly;

impl Resolve for LocalDnsOnly {
    fn resolve(&self, _: Name) -> Resolving {
        Box::pin(async { Err(io::Error::other("external DNS disabled for synthetic X").into()) })
    }
}

struct Call {
    line: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
    claim: Value,
}

enum Reply {
    Json(u16, Value),
    Redirect,
    Disconnect,
    Wait,
}

struct Stub {
    x: X,
    calls: UnboundedReceiver<Call>,
    task: JoinHandle<()>,
}

impl Stub {
    async fn new(workspace: &Workspace, replies: Vec<Reply>) -> Self {
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec!["api.x.com".to_owned()]).unwrap();
        let server = ServerConfig::builder_with_provider(Arc::new(
            tokio_rustls::rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der())),
        )
        .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(server));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut x = X::live().unwrap();
        x.client = provider_client(reqwest::Client::builder())
            .dns_resolver2(LocalDnsOnly)
            .resolve("api.x.com", listener.local_addr().unwrap())
            .add_root_certificate(reqwest::Certificate::from_der(cert.der()).unwrap())
            .build()
            .unwrap();
        let (sender, calls) = mpsc::unbounded_channel();
        let claim = workspace.claims().join(format!("{REQUEST_ID}.json"));
        let task = tokio::spawn(async move {
            let mut replies = replies.into_iter();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                let socket = acceptor.accept(socket).await.unwrap();
                let mut stream = BufReader::new(socket);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                let mut headers = BTreeMap::new();
                loop {
                    let mut header = String::new();
                    assert_ne!(stream.read_line(&mut header).await.unwrap(), 0);
                    if header == "\r\n" {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
                }
                let mut body = vec![
                    0;
                    headers
                        .get("content-length")
                        .map_or(0, |n| n.parse().unwrap())
                ];
                stream.read_exact(&mut body).await.unwrap();
                sender
                    .send(Call {
                        line: line.trim_end().to_owned(),
                        headers,
                        body,
                        claim: read_record(&claim),
                    })
                    .unwrap();
                match replies.next().expect("unexpected X request") {
                    Reply::Json(status, body) => {
                        let body = serde_json::to_vec(&body).unwrap();
                        let headers = format!(
                            "HTTP/1.1 {status} Stub\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        stream.write_all(headers.as_bytes()).await.unwrap();
                        stream.write_all(&body).await.unwrap();
                        stream.shutdown().await.unwrap();
                    }
                    Reply::Redirect => {
                        stream
                            .write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /redirect-target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await
                            .unwrap();
                        stream.shutdown().await.unwrap();
                    }
                    Reply::Disconnect => {}
                    Reply::Wait => std::future::pending::<()>().await,
                }
            }
        });
        Self { x, calls, task }
    }

    fn publisher(&self, fixture: &Value, workspace: &Workspace) -> Publisher {
        let member = Payload::XMember {
            access_token: "fixture-access-token".into(),
            refresh_token: "fixture-refresh-token".into(),
            user_id: fixture["config"]["destination"]["account"]
                .as_str()
                .unwrap()
                .into(),
            username: "synthetic".into(),
            expires_at: "2030-01-01T00:00:00Z".into(),
        };
        Publisher::new(
            self.x.clone(),
            serde_json::from_value(fixture["config"].clone()).unwrap(),
            CREDENTIAL_ID.to_owned(),
            member,
            workspace.claims(),
        )
        .unwrap()
    }

    fn assert_no_calls(&mut self) {
        assert!(matches!(
            self.calls.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn assert_call(call: Call, expected: &Value) {
    let url: url::Url = expected["url"].as_str().unwrap().parse().unwrap();
    assert_eq!(call.line, format!("POST {} HTTP/1.1", url.path()));
    assert_eq!(call.headers["host"], url.host_str().unwrap());
    assert_eq!(
        call.headers["authorization"],
        expected["headers"]["Authorization"].as_str().unwrap()
    );
    assert_eq!(
        call.headers.get("content-type").map(String::as_str),
        expected["headers"]["Content-Type"].as_str(),
    );
    assert_eq!(
        call.body,
        expected["body_utf8"].as_str().unwrap().as_bytes()
    );
    assert_eq!(call.claim, expected["durable_claim_at_send"]);
}

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn success_reply(fixture: &Value, index: usize) -> Reply {
    let response = &fixture["success"]["requests"][index]["response"];
    Reply::Json(
        response["status"].as_u64().unwrap() as u16,
        response["body"].clone(),
    )
}

#[tokio::test]
async fn pinned_assertions_and_error_order() {
    let fixture = fixture();
    let workspace = Workspace::new();
    let mut stub = Stub::new(&workspace, vec![]).await;
    let publisher = stub.publisher(&fixture, &workspace);
    let canonical = serde_json::to_vec(&fixture["handoff"]).unwrap();
    let approval = serde_json::to_vec(&fixture["handoff"]["approval"]).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&canonical)),
        fixture["canonical_handoff_sha256"]
    );
    assert_eq!(
        approval,
        fixture["canonical_approval_utf8"]
            .as_str()
            .unwrap()
            .as_bytes()
    );
    let challenge = Sha256::digest(&approval);
    assert_eq!(format!("{challenge:x}"), fixture["challenge_sha256"]);
    assert_eq!(
        URL_SAFE_NO_PAD.encode(challenge),
        fixture["challenge_base64url"]
    );
    let parsed = Handoff::parse(&canonical, REQUEST_ID).unwrap();
    let draft = parsed.verify(&publisher.owner_key).unwrap();
    assert_eq!(
        draft,
        fixture["draft_body_utf8"].as_str().unwrap().as_bytes()
    );
    assert!(parsed.approval.binds(&draft, &publisher.destination));

    for case in fixture["verification_cases"].as_array().unwrap() {
        let expected = case["expect"].as_str().unwrap();
        if expected == "success" {
            continue;
        }
        let mut handoff = fixture["handoff"].clone();
        for (pointer, replacement) in case["replace"].as_object().unwrap() {
            *handoff.pointer_mut(pointer).unwrap() = replacement.clone();
        }
        if case["case"] == "signed_covered_article" {
            let bytes = serde_json::to_vec(&handoff).unwrap();
            let parsed =
                Handoff::parse(&bytes, handoff["approval"]["request_id"].as_str().unwrap())
                    .unwrap();
            let body = parsed.verify(&publisher.owner_key).unwrap();
            assert!(parsed.approval.binds(&body, &publisher.destination));
            assert_eq!(check_draft(&body), Err(Error::ApprovalInvalid));
        }
        let result = publisher
            .publish_with_clock(&workspace.handoff(&handoff), || {
                case["now"].as_i64().unwrap()
            })
            .await;
        assert_eq!(
            result.unwrap_err().to_string(),
            expected,
            "{}",
            case["case"]
        );
        assert_eq!(fs::read_dir(workspace.claims()).unwrap().count(), 0);
        stub.assert_no_calls();
    }
}

#[tokio::test]
async fn success_checkpoints_and_replay() {
    let fixture = fixture();
    let workspace = Workspace::new();
    let mut stub = Stub::new(
        &workspace,
        vec![success_reply(&fixture, 0), success_reply(&fixture, 1)],
    )
    .await;
    let publisher = stub.publisher(&fixture, &workspace);
    let path = workspace.handoff(&fixture["handoff"]);
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await.unwrap(),
        fixture["success"]["result"]
    );
    for request in fixture["success"]["requests"].as_array().unwrap() {
        assert_call(stub.calls.try_recv().unwrap(), request);
    }
    assert_eq!(workspace.record(), fixture["success"]["claim_after"]);
    let restarted = stub.publisher(&fixture, &workspace);
    assert_eq!(restarted.claim_outcome(REQUEST_ID), Ok(()));
    assert_eq!(
        restarted.publish_with_clock(&path, || NOW).await,
        Err(Error::AlreadyClaimed)
    );
    assert_eq!(
        restarted.publish_with_clock(&path, || NOW + 1).await,
        Err(Error::ApprovalExpired)
    );
    assert_eq!(workspace.record(), fixture["success"]["claim_after"]);
    stub.assert_no_calls();
}

#[tokio::test]
async fn rejected_and_ambiguous_writes_preserve_the_draft() {
    let fixture = fixture();
    let rejected = &fixture["outcome_cases"][1];
    let interrupted = &fixture["outcome_cases"][2];
    for (reply, expected, record) in [
        (
            Reply::Json(
                rejected["response"]["status"].as_u64().unwrap() as u16,
                rejected["response"]["body"].clone(),
            ),
            Error::PublishFailed,
            rejected["claim_after_event"].clone(),
        ),
        (
            Reply::Disconnect,
            Error::PublishUncertain,
            interrupted["claim_after_event"].clone(),
        ),
        (
            Reply::Json(502, json!({"title":"Synthetic gateway failure"})),
            Error::PublishUncertain,
            interrupted["claim_after_event"].clone(),
        ),
        (
            Reply::Json(403, json!({"unrecognized":"response"})),
            Error::PublishUncertain,
            interrupted["claim_after_event"].clone(),
        ),
        (
            Reply::Json(200, json!({"data":{"post_id":"fixture-refresh-token"}})),
            Error::PublishUncertain,
            interrupted["claim_after_event"].clone(),
        ),
    ] {
        let workspace = Workspace::new();
        let mut stub = Stub::new(&workspace, vec![success_reply(&fixture, 0), reply]).await;
        let publisher = stub.publisher(&fixture, &workspace);
        let path = workspace.handoff(&fixture["handoff"]);
        assert_eq!(
            publisher.publish_with_clock(&path, || NOW).await,
            Err(expected)
        );
        for request in fixture["success"]["requests"].as_array().unwrap() {
            assert_call(stub.calls.try_recv().unwrap(), request);
        }
        assert_eq!(workspace.record(), record);
        let restarted = stub.publisher(&fixture, &workspace);
        assert_eq!(restarted.claim_outcome(REQUEST_ID), Err(expected));
        assert_eq!(
            restarted.publish_with_clock(&path, || NOW).await,
            Err(Error::AlreadyClaimed)
        );
        assert_eq!(workspace.record(), record);
        stub.assert_no_calls();
    }
}

#[tokio::test]
async fn redirects_make_signed_writes_uncertain_without_resending() {
    let fixture = fixture();

    let workspace = Workspace::new();
    let mut stub = Stub::new(&workspace, vec![Reply::Redirect]).await;
    let publisher = stub.publisher(&fixture, &workspace);
    let path = workspace.handoff(&fixture["handoff"]);
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::PublishUncertain)
    );
    assert_eq!(
        stub.calls.try_recv().unwrap().line,
        "POST /2/articles/draft HTTP/1.1"
    );
    stub.assert_no_calls();
    assert_eq!(workspace.record()["state"], "uncertain");
    assert!(workspace.record()["draft_id"].is_null());

    let workspace = Workspace::new();
    let mut stub = Stub::new(
        &workspace,
        vec![success_reply(&fixture, 0), Reply::Redirect],
    )
    .await;
    let publisher = stub.publisher(&fixture, &workspace);
    let path = workspace.handoff(&fixture["handoff"]);
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::PublishUncertain)
    );
    assert_eq!(
        stub.calls.try_recv().unwrap().line,
        "POST /2/articles/draft HTTP/1.1"
    );
    assert_eq!(
        stub.calls.try_recv().unwrap().line,
        "POST /2/articles/777/publish HTTP/1.1"
    );
    stub.assert_no_calls();
    assert_eq!(workspace.record()["state"], "uncertain");
    assert_eq!(workspace.record()["draft_id"], "777");
    assert!(workspace.record()["post_id"].is_null());
}

#[tokio::test]
async fn oversized_handoff_is_rejected_before_claim_or_x_request() {
    let fixture = fixture();
    let workspace = Workspace::new();
    let mut stub = Stub::new(&workspace, vec![]).await;
    let publisher = stub.publisher(&fixture, &workspace);
    let path = workspace.handoff(&fixture["handoff"]);
    fs::write(&path, vec![b' '; (MAX_HANDOFF_BYTES + 1) as usize]).unwrap();
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::ApprovalInvalid)
    );
    assert_eq!(fs::read_dir(workspace.claims()).unwrap().count(), 0);
    stub.assert_no_calls();
}

#[tokio::test]
async fn restart_leaves_unfinished_claims_in_place() {
    let fixture = fixture();
    for with_checkpoint in [false, true] {
        let workspace = Workspace::new();
        let replies = if with_checkpoint {
            vec![success_reply(&fixture, 0), Reply::Wait]
        } else {
            vec![Reply::Wait]
        };
        let mut stub = Stub::new(&workspace, replies).await;
        let publisher = stub.publisher(&fixture, &workspace);
        let path = workspace.handoff(&fixture["handoff"]);
        let running = tokio::spawn({
            let path = path.clone();
            async move { publisher.publish_with_clock(&path, || NOW).await }
        });
        let expected = fixture["success"]["requests"].as_array().unwrap();
        for request in &expected[..if with_checkpoint { 2 } else { 1 }] {
            let call = tokio::time::timeout(std::time::Duration::from_secs(5), stub.calls.recv())
                .await
                .unwrap()
                .unwrap();
            assert_call(call, request);
        }
        let concurrent = stub.publisher(&fixture, &workspace);
        assert_eq!(
            concurrent.publish_with_clock(&path, || NOW).await,
            Err(Error::AlreadyClaimed)
        );
        let before = workspace.record();
        running.abort();
        assert!(running.await.unwrap_err().is_cancelled());
        let restarted = stub.publisher(&fixture, &workspace);
        assert_eq!(
            restarted.claim_outcome(REQUEST_ID),
            Err(Error::PublishUncertain)
        );
        assert_eq!(
            restarted.publish_with_clock(&path, || NOW).await,
            Err(Error::AlreadyClaimed)
        );
        assert_eq!(workspace.record(), before);
        stub.assert_no_calls();
    }
}

#[tokio::test]
async fn invalid_files_and_actual_member_binding_precede_claims() {
    let fixture = fixture();
    let workspace = Workspace::new();
    let mut stub = Stub::new(&workspace, vec![]).await;
    let mut publisher = stub.publisher(&fixture, &workspace);
    let path = workspace.handoff(&fixture["handoff"]);
    let original = fs::read(&path).unwrap();
    for malformed in [
        format!("{}\n", String::from_utf8_lossy(&original)),
        String::from_utf8_lossy(&original).replacen(
            "\"approval\":",
            "\"approval\":{},\"approval\":",
            1,
        ),
        String::from_utf8_lossy(&original).replacen("\"draft_body\":\"", "\"draft_body\":\"=", 1),
    ] {
        fs::write(&path, malformed).unwrap();
        assert_eq!(
            publisher.publish_with_clock(&path, || NOW).await,
            Err(Error::ApprovalInvalid)
        );
    }
    fs::remove_file(&path).unwrap();
    let wrong_name = workspace.0.join("wrong-name.json");
    fs::write(&wrong_name, original).unwrap();
    symlink(&wrong_name, &path).unwrap();
    for invalid in [&wrong_name, &path] {
        assert_eq!(
            publisher.publish_with_clock(invalid, || NOW).await,
            Err(Error::ApprovalInvalid)
        );
    }
    fs::remove_file(&path).unwrap();
    let path = workspace.handoff(&fixture["handoff"]);
    if let Payload::XMember { user_id, .. } = &mut publisher.member {
        *user_id = "42".to_owned();
    }
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::BindingMismatch)
    );
    publisher = stub.publisher(&fixture, &workspace);
    publisher.member_id = "418f720a-4495-47a2-9037-926b549ba043".into();
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::BindingMismatch)
    );
    publisher = stub.publisher(&fixture, &workspace);
    publisher.state_dir = workspace.0.join("missing");
    assert_eq!(
        publisher.publish_with_clock(&path, || NOW).await,
        Err(Error::PublishFailed)
    );
    assert_eq!(fs::read_dir(workspace.claims()).unwrap().count(), 0);
    stub.assert_no_calls();
}

#[test]
fn rejects_null_cover_media() {
    assert_eq!(
        check_draft(br#"{"title":"Example","content_state":{"blocks":[{}],"entities":[]},"cover_media":null}"#),
        Err(Error::ApprovalInvalid)
    );
}

#[test]
fn rejects_cover_media_id() {
    assert_eq!(
        check_draft(br#"{"title":"Example","content_state":{"blocks":[{}],"entities":[]},"cover_media_id":"123"}"#),
        Err(Error::ApprovalInvalid)
    );
}

#[test]
fn rejects_extra_content_state_fields() {
    assert_eq!(
        check_draft(
            br#"{"title":"Example","content_state":{"blocks":[{}],"entities":[],"extra":true}}"#
        ),
        Err(Error::ApprovalInvalid)
    );
}
