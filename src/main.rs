use kirzner::{
    AppState, BusinessStore, browser_runner, campaign, campaigns_track, credentials,
    http::router_with_credentials,
    linkedin,
    model::{Command, DraftEvidenceKind, OverwriteCheck},
    monitoring::{Collector, Platforms},
    publish, x,
};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "Usage:\n  kirzner [--master-key-file <PATH> [--master-key-previous-file <PATH>]] [command]\n  kirzner article import <markdown-path>\n  \
    kirzner workspace settings show [--json]\n  \
    kirzner workspace settings set [--brand-name <v>] [--site-url <v>] [--enabled-channels <csv>] [--voice-notes <v>] [--schedule-notes <v>]\n  \
    kirzner publish package --experiment <id> --version <n> --article <id-or-path> \
    --platform <generic|juejin|zhihu|csdn|segmentfault|cnblogs|v2ex|jianshu| \
    oschina|wechat_oa|x_article> \
    --out <dir> [--export-plan <path>]\n  \
    kirzner publish video-package --experiment <id> --version <n> --platform wechat_channels \
    --video <path> [--cover <path>] --title <title> [--description <desc>] [--tags <csv>] --out <dir>\n  \
    kirzner publish record --experiment <id> --version <n> --package-digest <sha256> \
    --url <https-url>\n  kirzner campaign <plan|status|approve|run> <campaign.md>\n  \
    kirzner campaign-track import [--upsert] <manifest.json>\n  \
    kirzner campaign-track preflight <slug> [--post <post-slug>] [--json]\n  \
    kirzner campaign-track mark-posted --campaign <id-or-slug> --post <id-or-slug> \
    --channel <channel> [--posted-url <https-url>] [--owner-steps <n>]\n  \
    kirzner publish prepare --attempt <id> --version <n> --package-digest <sha256> \
    --overwrite-check <empty|matching_digest|populated_conflict> \
    --evidence-kind <synthetic|operator_live> \
    --evidence <text>\n  \
    kirzner publish verify-draft --attempt <id> --version <n> --package-digest <sha256> \
    --draft-id <id> [--draft-url <https-url>] --readback-digest <sha256> \
    --evidence-kind <synthetic|operator_live>\n  \
    kirzner publish unknown --attempt <id> --version <n> --package-digest <sha256> \
    --evidence-kind <synthetic|operator_live> --reason <text>\n  \
    kirzner publish reconcile-draft --attempt <id> --evidence-kind <synthetic|operator_live> \
    --note <text> --readback-evidence <text>\n  \
    kirzner publish status [--experiment <id>] [--attempt <id>] [--json]\n  \
    kirzner campaign reconcile <campaign.md> <item> --absent\n  \
    kirzner campaign check-bluesky-health [url]\n  \
    kirzner campaign run <campaign.md> --github-update-token-file <path>\n  \
    kirzner campaign run <campaign.md> --use-credential-store \
    [--bluesky-credential <id>] [--github-credential <id>]\n  \
    kirzner monitoring collect [--platform bluesky|vercel|x|all] [--track-path <project_id>=<path>]...\n  \
    kirzner credentials <import-env|rotate-kek|list>\n  \
    kirzner credentials import-linkedin-app [--file <secret-file>]\n  \
    kirzner publish linkedin --credential <id> --post <post.json> \
    [--approval-hash <sha256>] [--api-version <YYYYMM>]\n  \
    kirzner credentials import-x-app [--file <secret-file>]\n  \
    kirzner credentials import-dev-key [--account-id <id>] [--expected-username <name>] < <private-key-file>\n  \
    kirzner credentials import-browser-session --provider <juejin|zhihu|xiaohongshu|wechat_oa> \
    --account <id> [--file <storage-state.json>]\n  \
    kirzner browser prefill --platform <juejin|zhihu|xiaohongshu|wechat_oa> \
    --credential <id> --post <draft.json> [--approval-hash <sha256>]\n  \
    kirzner browser prefill --platform <platform> --credential <id> --title <title> --body <body> \
    [--image <path>]... [--approval-hash <sha256>]\n  \
    kirzner browser prefill --campaign <slug> --post <post-slug> [--channel <platform>] \
    [--credential <id>] [--allow-draft] [--allow-held] [--approval-hash <sha256>]\n  \
    kirzner publish x --credential <id> --post <publication.json> [--approval-hash <sha256>]\n  \
    kirzner publish x --campaign <slug> --post <post-slug> [--credential <id>] \
    [--allow-draft] [--allow-held] [--reply-to <tweet-id>] [--approval-hash <sha256>]\n  \
    kirzner publish approved-x-article <handoff.json> <trust.json> <member.json> <state-dir>\n  \
    kirzner publish preview-dev-delivery --account-id <id> --version <n> --canonical-url <url> \
    --title <title> --markdown <path> --disclosure <none|some_ai> [--tags <csv>] \
    --dispatch-at <UTC-RFC3339>\n  \
    kirzner publish deliver-dev <same review flags> --credential <id> \
    --approval-hash <delivery-sha256> --writer-policy kirzner-only\n  \
    kirzner publish preview-dev-draft --account-id <id> --version <n> --canonical-url <url> \
    --title <title> --markdown <path> --disclosure <none|some_ai> [--tags <csv>]\n  \
    kirzner publish <create-dev-draft|reconcile-dev-draft> --account-id <id> --version <n> \
    --canonical-url <url> --title <title> --markdown <path> --disclosure <none|some_ai> \
    [--tags <csv>] --credential <id> --approval-hash <sha256>\n  \
    kirzner publish preview-dev-publication --draft-id <id> --account-id <id> --version <n> \
    --canonical-url <url> --title <title> --markdown <path> --disclosure <none|some_ai> [--tags <csv>]\n  \
    kirzner publish publish-dev-draft <same review flags> --credential <id> \
    --approval-hash <publication-sha256> --writer-policy kirzner-only\n  \
    kirzner publish bluesky --campaign <slug> --post <post-slug> [--credential <id>] \
    [--allow-draft] [--allow-held] [--approval-hash <sha256>]\n  \
    kirzner publish bluesky --reply-to <parent-at-uri> --reply-cid <parent-cid> \
    [--root-uri <root-at-uri> --root-cid <root-cid>] --text <text> [--credential <id>] \
    [--approval-hash <sha256>]\n  \
    kirzner credentials issue-token --scope <owner|agent|monitoring> --actor <actor_id> \
    [--capabilities <comma-separated-allowlist>]";

#[derive(Default)]
struct KeyFiles {
    current: Option<PathBuf>,
    previous: Option<PathBuf>,
}

impl KeyFiles {
    fn parse(mut args: impl Iterator<Item = OsString>) -> io::Result<(Self, Vec<OsString>)> {
        let mut files = Self::default();
        let mut command = Vec::new();
        while let Some(arg) = args.next() {
            let path = match arg.to_str() {
                Some("--master-key-file") => &mut files.current,
                Some("--master-key-previous-file") => &mut files.previous,
                _ => {
                    command.push(arg);
                    continue;
                }
            };
            if path.is_some() {
                return Err(usage());
            }
            let value = args
                .next()
                .filter(|value| !value.is_empty() && !value.as_encoded_bytes().starts_with(b"--"))
                .ok_or_else(usage)?;
            *path = Some(PathBuf::from(value));
        }
        if files.current.is_none() && files.previous.is_some() {
            return Err(usage());
        }
        Ok((files, command))
    }

    fn load(&self) -> Result<credentials::crypto::Keys, credentials::Error> {
        credentials::crypto::Keys::load(self.current.as_deref(), self.previous.as_deref())
    }
}

enum Cli<'a> {
    Import(&'a Path),
    Package(publish::PackageRequest<'a>, Option<&'a Path>),
    VideoPackage(publish::VideoPackageInput<'a>),
    Record {
        experiment_id: &'a str,
        version: u32,
        digest: &'a str,
        url: &'a str,
    },
    Status {
        experiment_id: Option<String>,
        attempt_id: Option<String>,
        json: bool,
    },
    Draft(Command),
}

fn status_args(args: &[OsString]) -> io::Result<(Option<String>, Option<String>, bool)> {
    let mut experiment_id = None;
    let mut attempt_id = None;
    let mut json = false;
    let mut index = 0;
    while index < args.len() {
        match text(&args[index])? {
            "--json" if !json => {
                json = true;
                index += 1;
            }
            "--experiment" if experiment_id.is_none() && index + 1 < args.len() => {
                let value = text(&args[index + 1])?;
                if value.starts_with("--") || value.is_empty() {
                    return Err(usage());
                }
                experiment_id = Some(value.to_owned());
                index += 2;
            }
            "--attempt" if attempt_id.is_none() && index + 1 < args.len() => {
                let value = text(&args[index + 1])?;
                if value.starts_with("--") || value.is_empty() {
                    return Err(usage());
                }
                attempt_id = Some(value.to_owned());
                index += 2;
            }
            _ => return Err(usage()),
        }
    }
    Ok((experiment_id, attempt_id, json))
}

fn evidence_kind(value: &str) -> io::Result<DraftEvidenceKind> {
    match value {
        "synthetic" => Ok(DraftEvidenceKind::Synthetic),
        "operator_live" => Ok(DraftEvidenceKind::OperatorLive),
        _ => Err(usage()),
    }
}

fn usage() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, USAGE)
}

fn text(value: &OsStr) -> io::Result<&str> {
    value.to_str().ok_or_else(usage)
}

fn flags<'a>(args: &'a [OsString], expected: &[&str]) -> io::Result<BTreeMap<&'a str, &'a OsStr>> {
    let mut found = BTreeMap::new();
    if args.len() != expected.len() * 2 {
        return Err(usage());
    }
    for pair in args.chunks_exact(2) {
        let key = text(&pair[0])?;
        if !expected.contains(&key) || found.insert(key, pair[1].as_os_str()).is_some() {
            return Err(usage());
        }
    }
    Ok(found)
}

fn flags_optional<'a>(
    args: &'a [OsString],
    required: &[&str],
    optional: &[&str],
) -> io::Result<BTreeMap<&'a str, &'a OsStr>> {
    if !args.len().is_multiple_of(2) {
        return Err(usage());
    }
    let mut found = BTreeMap::new();
    for pair in args.chunks_exact(2) {
        let key = text(&pair[0])?;
        if (!required.contains(&key) && !optional.contains(&key))
            || found.insert(key, pair[1].as_os_str()).is_some()
        {
            return Err(usage());
        }
    }
    if required.iter().any(|key| !found.contains_key(key)) {
        return Err(usage());
    }
    Ok(found)
}

fn parse_cli(args: &[OsString]) -> io::Result<Option<Cli<'_>>> {
    match args {
        [] => Ok(None),
        [noun, verb, path] if noun == "article" && verb == "import" => {
            Ok(Some(Cli::Import(Path::new(path))))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "package" => {
            let args = flags_optional(
                args,
                &[
                    "--experiment",
                    "--version",
                    "--article",
                    "--platform",
                    "--out",
                ],
                &["--export-plan"],
            )?;
            Ok(Some(Cli::Package(
                publish::PackageRequest {
                    experiment_id: text(args["--experiment"])?,
                    version: text(args["--version"])?.parse().map_err(|_| usage())?,
                    article: args["--article"],
                    platform: text(args["--platform"])?,
                    out: Path::new(args["--out"]),
                },
                args.get("--export-plan").copied().map(Path::new),
            )))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "video-package" => {
            let args = flags_optional(
                args,
                &[
                    "--experiment",
                    "--version",
                    "--platform",
                    "--video",
                    "--title",
                    "--out",
                ],
                &["--cover", "--description", "--tags"],
            )?;
            let tags = args.get("--tags").copied().map(text).transpose()?;
            Ok(Some(Cli::VideoPackage(publish::VideoPackageInput {
                experiment_id: text(args["--experiment"])?,
                version: text(args["--version"])?.parse().map_err(|_| usage())?,
                platform: text(args["--platform"])?,
                video: Path::new(args["--video"]),
                cover: args.get("--cover").copied().map(Path::new),
                title: text(args["--title"])?,
                description: args.get("--description").copied().map(text).transpose()?,
                tags: tags.map_or_else(Vec::new, |tags| tags.split(',').collect()),
                out: Path::new(args["--out"]),
            })))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "record" => {
            let args = flags(
                args,
                &["--experiment", "--version", "--package-digest", "--url"],
            )?;
            Ok(Some(Cli::Record {
                experiment_id: text(args["--experiment"])?,
                version: text(args["--version"])?.parse().map_err(|_| usage())?,
                digest: text(args["--package-digest"])?,
                url: text(args["--url"])?,
            }))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "status" => {
            let (experiment_id, attempt_id, json) = status_args(args)?;
            Ok(Some(Cli::Status {
                experiment_id,
                attempt_id,
                json,
            }))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "prepare" => {
            let args = flags(
                args,
                &[
                    "--attempt",
                    "--version",
                    "--package-digest",
                    "--overwrite-check",
                    "--evidence-kind",
                    "--evidence",
                ],
            )?;
            let overwrite_check = match text(args["--overwrite-check"])? {
                "empty" => OverwriteCheck::Empty,
                "matching_digest" => OverwriteCheck::MatchingDigest,
                "populated_conflict" => OverwriteCheck::PopulatedConflict,
                _ => return Err(usage()),
            };
            Ok(Some(Cli::Draft(Command::PrepareDraft {
                attempt_id: text(args["--attempt"])?.into(),
                version: text(args["--version"])?.parse().map_err(|_| usage())?,
                package_digest: text(args["--package-digest"])?.into(),
                evidence_kind: evidence_kind(text(args["--evidence-kind"])?)?,
                overwrite_check,
                evidence: text(args["--evidence"])?.into(),
            })))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "verify-draft" => {
            let args = flags_optional(
                args,
                &[
                    "--attempt",
                    "--version",
                    "--package-digest",
                    "--draft-id",
                    "--readback-digest",
                    "--evidence-kind",
                ],
                &["--draft-url"],
            )?;
            Ok(Some(Cli::Draft(Command::VerifyDraft {
                attempt_id: text(args["--attempt"])?.into(),
                version: text(args["--version"])?.parse().map_err(|_| usage())?,
                package_digest: text(args["--package-digest"])?.into(),
                draft_id: text(args["--draft-id"])?.into(),
                draft_url: args
                    .get("--draft-url")
                    .map(|value| text(value).map(str::to_owned))
                    .transpose()?,
                readback_digest: text(args["--readback-digest"])?.into(),
                evidence_kind: evidence_kind(text(args["--evidence-kind"])?)?,
                note: None,
            })))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "unknown" => {
            let args = flags(
                args,
                &[
                    "--attempt",
                    "--version",
                    "--package-digest",
                    "--evidence-kind",
                    "--reason",
                ],
            )?;
            Ok(Some(Cli::Draft(Command::UnknownDraft {
                attempt_id: text(args["--attempt"])?.into(),
                version: text(args["--version"])?.parse().map_err(|_| usage())?,
                package_digest: text(args["--package-digest"])?.into(),
                evidence_kind: evidence_kind(text(args["--evidence-kind"])?)?,
                reason: text(args["--reason"])?.into(),
            })))
        }
        [noun, verb, args @ ..] if noun == "publish" && verb == "reconcile-draft" => {
            let args = flags(
                args,
                &[
                    "--attempt",
                    "--evidence-kind",
                    "--note",
                    "--readback-evidence",
                ],
            )?;
            Ok(Some(Cli::Draft(Command::ReconcileDraft {
                attempt_id: text(args["--attempt"])?.into(),
                evidence_kind: evidence_kind(text(args["--evidence-kind"])?)?,
                note: text(args["--note"])?.into(),
                readback_evidence: text(args["--readback-evidence"])?.into(),
            })))
        }
        _ => Err(usage()),
    }
}

impl Cli<'_> {
    async fn run(self, store: &BusinessStore, data: &Path) -> Result<(), publish::PublishError> {
        match self {
            Self::Import(path) => {
                let article = publish::import_article(store, data, path).await?;
                println!("{} {}", article.id, article.source_sha256);
            }
            Self::Package(request, plan) => {
                let package = if let Some(plan) = plan {
                    publish::package_edition(store, data, request, plan).await?
                } else {
                    publish::package(store, data, request).await?
                };
                print_package(package);
            }
            Self::VideoPackage(request) => {
                print_package(publish::package_video(store, data, request).await?);
            }
            Self::Record {
                experiment_id,
                version,
                digest,
                url,
            } => {
                let action = publish::record(store, experiment_id, version, digest, url).await?;
                println!("{} {}", action.id, action.reference);
            }
            Self::Draft(command) => publish::transition_draft(store, command).await?,
            Self::Status { .. } => unreachable!("status uses the read-only database connection"),
        }
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let (key_files, args) = KeyFiles::parse(std::env::args_os().skip(1))?;
    let data = default_data_dir(
        std::env::var_os("KIRZNER_DATA_DIR"),
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
    );
    #[cfg(unix)]
    if let [group, verb, paths @ ..] = args.as_slice()
        && group == "publish"
        && verb == "approved-x-article"
    {
        use x::signed_articles::{Error, Publisher};
        let result = match paths {
            [handoff, config, member, state_dir] => {
                match Publisher::from_files(
                    Path::new(config),
                    Path::new(member),
                    Path::new(state_dir),
                ) {
                    Ok(publisher) => publisher.publish(Path::new(handoff)).await,
                    Err(error) => Err(error),
                }
            }
            _ => Err(Error::PublishFailed),
        };
        return Ok(match result {
            Ok(url) => {
                println!("{url}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        });
    }
    if let [group, rest @ ..] = args.as_slice()
        && group == "campaign-track"
    {
        if matches!(rest, [option] if option == "--help")
            || matches!(rest, [verb, option] if verb == "mark-posted" && option == "--help")
        {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        if let [verb, options @ ..] = rest
            && verb == "mark-posted"
        {
            let options = flags_optional(
                options,
                &["--campaign", "--post", "--channel"],
                &["--posted-url", "--owner-steps"],
            )?;
            let campaign = text(options["--campaign"])?;
            let post = text(options["--post"])?;
            let channel = text(options["--channel"])?;
            let posted_url = options.get("--posted-url").copied().map(text).transpose()?;
            let owner_steps = options
                .get("--owner-steps")
                .copied()
                .map(text)
                .transpose()?
                .map(str::parse::<u32>)
                .transpose()
                .map_err(|_| usage())?;
            if [campaign, post, channel]
                .iter()
                .any(|value| value.starts_with('-'))
            {
                return Err(usage().into());
            }
            let store = open_business_store(&data).await?;
            let item = store
                .campaign_store()
                .mark_posted(
                    campaign,
                    post,
                    channel,
                    posted_url.map(str::to_owned),
                    owner_steps,
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&item)?);
            return Ok(ExitCode::SUCCESS);
        }
        if let [verb, slug, options @ ..] = rest
            && verb == "preflight"
        {
            return campaign_preflight(&data, slug, options).await;
        }
        let (manifest, upsert) = match rest {
            [verb, manifest] if verb == "import" && manifest != "--upsert" => (manifest, false),
            [verb, flag, manifest] if verb == "import" && flag == "--upsert" => (manifest, true),
            _ => return Err(usage().into()),
        };
        let store = open_business_store(&data).await?;
        let campaigns = store.campaign_store();
        let campaign = if upsert {
            campaigns.upsert(Path::new(manifest), &data).await?
        } else {
            campaigns.import(Path::new(manifest), &data).await?
        };
        println!("{}", serde_json::to_string_pretty(&campaign)?);
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, rest @ ..] = args.as_slice()
        && group == "monitoring"
    {
        let [verb, flags @ ..] = rest else {
            return Err(usage().into());
        };
        if verb != "collect" {
            return Err(usage().into());
        }
        let mut platforms = None;
        let mut track_paths = Vec::new();
        for pair in flags.chunks(2) {
            let [flag, value] = pair else {
                return Err(usage().into());
            };
            match text(flag)? {
                "--platform" if platforms.is_none() => {
                    platforms = Some(match text(value)? {
                        "bluesky" => Platforms::Bluesky,
                        "vercel" => Platforms::Vercel,
                        "x" => Platforms::X,
                        "all" => Platforms::All,
                        _ => return Err(usage().into()),
                    });
                }
                "--track-path" => {
                    let spec = text(value)?;
                    if spec.split_once('=').is_none() {
                        return Err(usage().into());
                    }
                    track_paths.push(spec.to_owned());
                }
                _ => return Err(usage().into()),
            }
        }
        let keys = key_files.load()?;
        let store = open_business_store(&data).await?;
        let credentials = store.credential_database().open(keys).await?;
        let collected = Collector::live()?
            .collect(
                &store,
                &credentials,
                platforms.unwrap_or(Platforms::All),
                time::OffsetDateTime::now_utc(),
                &track_paths,
            )
            .await?;
        println!("{}", serde_json::to_string(&collected)?);
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(unix)]
    if let [group, verb, rest @ ..] = args.as_slice()
        && group == "browser"
        && verb == "prefill"
    {
        browser_cli(&data, rest, &key_files).await?;
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, rest @ ..] = args.as_slice()
        && group == "credentials"
    {
        if let [verb, options @ ..] = rest
            && verb == "import-dev-key"
        {
            return Ok(match import_dev_key(&data, options, &key_files).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            });
        }
        if let [verb] = rest
            && verb == "list"
        {
            return Ok(match credentials_list(&data, &key_files).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            });
        }
        credentials_cli(&data, rest, &key_files).await?;
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, noun, verb, rest @ ..] = args.as_slice()
        && group == "workspace"
        && noun == "settings"
    {
        let store = open_business_store(&data).await?;
        let mut workspace = store.load_workspace("local").await?;
        if verb == "show" {
            if !rest.is_empty() && rest != [OsString::from("--json")] {
                return Err(usage().into());
            }
            println!("{}", serde_json::to_string_pretty(&workspace.settings)?);
            return Ok(ExitCode::SUCCESS);
        }
        if verb != "set" || rest.len() % 2 != 0 {
            return Err(usage().into());
        }
        let mut settings = workspace.settings.clone();
        let mut provided = BTreeMap::new();
        for pair in rest.chunks_exact(2) {
            let key = text(&pair[0])?;
            let value = text(&pair[1])?;
            if provided.insert(key, ()).is_some() {
                return Err(usage().into());
            }
            match key {
                "--brand-name" => settings.brand_name = value.into(),
                "--site-url" => settings.site_url = value.into(),
                "--voice-notes" => settings.voice_notes = value.into(),
                "--schedule-notes" => settings.schedule_notes = value.into(),
                "--enabled-channels" => {
                    settings.enabled_channels = if value.is_empty() {
                        vec![]
                    } else {
                        value.split(',').map(str::to_owned).collect()
                    }
                }
                _ => return Err(usage().into()),
            }
        }
        let expected = workspace.revision;
        let applied =
            kirzner::marketing::apply(&mut workspace, Command::SaveSettings { settings })?;
        if applied.changed {
            workspace.revision += 1;
            store.commit_workspace(expected, &workspace).await?;
        }
        println!("{}", serde_json::to_string_pretty(&workspace.settings)?);
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, command, rest @ ..] = args.as_slice()
        && group == "publish"
        && matches!(
            command.to_str(),
            Some(
                "preview-dev-draft"
                    | "create-dev-draft"
                    | "reconcile-dev-draft"
                    | "preview-dev-publication"
                    | "publish-dev-draft"
                    | "preview-dev-delivery"
                    | "deliver-dev"
            )
        )
    {
        let public = command == "preview-dev-publication" || command == "publish-dev-draft";
        let delivery = command == "preview-dev-delivery" || command == "deliver-dev";
        let preview_only = command
            .to_str()
            .is_some_and(|command| command.starts_with("preview-"));
        let mut required = vec![
            "--account-id",
            "--version",
            "--canonical-url",
            "--title",
            "--markdown",
            "--disclosure",
        ];
        if public {
            required.push("--draft-id");
        }
        if delivery {
            required.push("--dispatch-at");
        }
        if !preview_only {
            required.extend(["--credential", "--approval-hash"]);
            if public || delivery {
                required.push("--writer-policy");
            }
        }
        let options = flags_optional(rest, &required, &["--tags"])?;
        let account_id = text(options["--account-id"])?
            .parse()
            .map_err(|_| usage())?;
        let version = text(options["--version"])?.parse().map_err(|_| usage())?;
        let tags = options
            .get("--tags")
            .map(|value| text(value).map(|csv| csv.split(',').collect::<Vec<_>>()))
            .transpose()?
            .unwrap_or_default();
        let disclosure = match text(options["--disclosure"])? {
            "none" => publish::DevDisclosure::None,
            "some_ai" => publish::DevDisclosure::SomeAi,
            _ => return Err(usage().into()),
        };
        let markdown = std::fs::read_to_string(options["--markdown"])?;
        let review = publish::DevDraftReview::new(
            account_id,
            version,
            text(options["--canonical-url"])?,
            text(options["--title"])?,
            &markdown,
            &tags,
            disclosure,
        )?;
        if public || delivery {
            if !preview_only && text(options["--writer-policy"])? != "kirzner-only" {
                return Err(usage().into());
            }
            let alert_operator = |draft_id, alert: &str| {
                let _ = writeln!(io::stderr(), "DEV article {draft_id}: {alert}");
            };
            let outcome = if delivery {
                let dispatch_at = text(options["--dispatch-at"])?;
                if !dispatch_at.ends_with('Z') {
                    return Err(usage().into());
                }
                let dispatch_at = time::OffsetDateTime::parse(
                    dispatch_at,
                    &time::format_description::well_known::Rfc3339,
                )?;
                let final_review = publish::DevDelivery::new(&review, dispatch_at)?;
                if preview_only {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&final_review.preview()?)?
                    );
                    return Ok(ExitCode::SUCCESS);
                }
                let store = if final_review.dispatch_expired() {
                    let url = format!("sqlite://{}", data.join("kirzner.sqlite3").display());
                    BusinessStore::connect_readonly(&url).await?
                } else {
                    open_business_store(&data).await?
                };
                final_review
                    .deliver(
                        &store,
                        || key_files.load(),
                        text(options["--credential"])?,
                        text(options["--approval-hash"])?,
                        alert_operator,
                    )
                    .await?
            } else {
                let draft_id = text(options["--draft-id"])?.parse().map_err(|_| usage())?;
                let publication = publish::DevPublication::new(&review, draft_id)?;
                if preview_only {
                    println!("{}", serde_json::to_string_pretty(&publication.preview()?)?);
                    return Ok(ExitCode::SUCCESS);
                }
                let credential = text(options["--credential"])?;
                let hash = text(options["--approval-hash"])?;
                let keys = key_files.load()?;
                publication
                    .publish(
                        &open_business_store(&data).await?,
                        keys,
                        credential,
                        hash,
                        |alert| alert_operator(draft_id, alert),
                    )
                    .await?
            };
            println!("{}", serde_json::to_string_pretty(&outcome)?);
            return Ok(
                if matches!(outcome, publish::DevPublicationOutcome::Public { .. }) {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                },
            );
        }
        if preview_only {
            println!("{}", serde_json::to_string_pretty(&review.preview()?)?);
            return Ok(ExitCode::SUCCESS);
        }
        let mode = if command == "create-dev-draft" {
            publish::DevDraftMode::Create
        } else {
            publish::DevDraftMode::Reconcile
        };
        let credential = text(options["--credential"])?;
        let hash = text(options["--approval-hash"])?;
        let keys = key_files.load()?;
        let outcome = publish::execute_dev_draft(
            &open_business_store(&data).await?,
            keys,
            credential,
            &review,
            hash,
            mode,
        )
        .await?;
        println!("{}", serde_json::to_string_pretty(&outcome)?);
        return Ok(if outcome == publish::DevDraftOutcome::Unknown {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        });
    }
    if let [group, command, rest @ ..] = args.as_slice()
        && group == "publish"
        && command == "linkedin"
    {
        linkedin_cli(&data, rest, &key_files).await?;
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, command, rest @ ..] = args.as_slice()
        && group == "publish"
        && command == "x"
    {
        x_cli(&data, rest, &key_files).await?;
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, command, rest @ ..] = args.as_slice()
        && group == "publish"
        && command == "bluesky"
    {
        bluesky_cli(&data, rest, &key_files).await?;
        return Ok(ExitCode::SUCCESS);
    }
    if let [group, command, rest @ ..] = args.as_slice()
        && group == "campaign"
    {
        match (command.to_str(), rest) {
            (Some("run"), [file, flags @ ..])
                if flags.is_empty()
                    || matches!(flags, [option, _] if option == "--github-update-token-file") =>
            {
                let github = match flags {
                    [_, path] => {
                        campaign::GitHubReleases::for_release_update_token_file(Path::new(path))?
                    }
                    _ => campaign::GitHubReleases::from_env()?,
                };
                let results = campaign::run_campaign(
                    &std::env::current_dir()?,
                    text(file)?,
                    &github,
                    &campaign::Bluesky::from_env()?,
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&results)?);
                return Ok(if results.iter().all(|result| result.status == "public") {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }
            (Some("run"), [file, option, flags @ ..]) if option == "--use-credential-store" => {
                let flags =
                    flags_optional(flags, &[], &["--bluesky-credential", "--github-credential"])?;
                let bluesky_id = flags
                    .get("--bluesky-credential")
                    .map(|value| text(value))
                    .transpose()?;
                let github_id = flags
                    .get("--github-credential")
                    .map(|value| text(value))
                    .transpose()?;
                if (bluesky_id.is_none() && github_id.is_none())
                    || [bluesky_id, github_id]
                        .into_iter()
                        .flatten()
                        .any(|id| !credentials::crypto::valid_id(id))
                {
                    return Err(usage().into());
                }
                let file = text(file)?;
                let store = open_credential_store(&data, &key_files).await?;
                let results = campaign::run_campaign_with_credentials(
                    &std::env::current_dir()?,
                    file,
                    campaign::CampaignCredentials {
                        store: &store,
                        github_id,
                        bluesky_id,
                    },
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&results)?);
                return Ok(if results.iter().all(|result| result.status == "public") {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }
            (Some("reconcile"), [file, item, option]) if option == "--absent" => {
                let record = campaign::reconcile_absent(
                    &std::env::current_dir()?,
                    text(file)?,
                    text(item)?,
                    &campaign::Bluesky::from_env()?,
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&record)?);
                return Ok(ExitCode::SUCCESS);
            }
            (Some("check-bluesky-health"), [] | [_]) => {
                let url = rest.first().map(|url| text(url)).transpose()?;
                let status = campaign::Bluesky::from_env()?.health(url).await?;
                println!("Kirzner Bluesky health: HTTP {status}");
                return Ok(if status == 200 {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }
            _ => {}
        }
    }
    if args.len() == 3 && args[0] == "campaign" {
        let command = args[1].to_str().ok_or_else(usage)?;
        let file = args[2].to_str().ok_or_else(usage)?;
        let root = std::env::current_dir()?;
        let output = match command {
            "plan" => kirzner::campaign::campaign_plan(&root, file)?,
            "status" => kirzner::campaign::campaign_status(&root, file)?,
            "approve" => {
                if !std::io::IsTerminal::is_terminal(&std::io::stdin())
                    || !std::io::IsTerminal::is_terminal(&std::io::stdout())
                {
                    return Err("Approve from an interactive operator terminal".into());
                }
                let reviewed = kirzner::campaign::campaign_plan(&root, file)?;
                if reviewed["actions"].as_array().is_none_or(Vec::is_empty) {
                    return Err("No runnable campaign actions to approve".into());
                }
                println!("{}", serde_json::to_string_pretty(&reviewed)?);
                eprint!("Approve this batch? [y/N] ");
                use std::io::Write;
                std::io::stderr().flush()?;
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer)?;
                if !answer.trim().eq_ignore_ascii_case("y") {
                    return Err("Approval cancelled".into());
                }
                let digest = reviewed["digest"]
                    .as_str()
                    .ok_or("Missing reviewed digest")?;
                serde_json::to_value(kirzner::campaign::campaign_approve(&root, file, digest)?)?
            }
            _ => return Err(usage().into()),
        };
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(ExitCode::SUCCESS);
    }
    let cli = parse_cli(&args)?;
    let cli = match cli {
        Some(Cli::Status {
            experiment_id,
            attempt_id,
            json,
        }) => {
            let database = data.join("kirzner.sqlite3");
            if database.is_file() {
                let url = format!("sqlite://{}", database.display());
                let store = BusinessStore::connect_readonly(&url).await?;
                let workspace = store.read_workspace("local").await?;
                print_publish_status(
                    workspace.as_ref(),
                    experiment_id.as_deref(),
                    attempt_id.as_deref(),
                    json,
                )?;
            } else {
                print_publish_status(None, experiment_id.as_deref(), attempt_id.as_deref(), json)?;
            }
            return Ok(ExitCode::SUCCESS);
        }
        cli => cli,
    };
    if let Some(cli) = cli {
        let store = open_business_store(&data).await?;
        cli.run(&store, &data).await?;
        return Ok(ExitCode::SUCCESS);
    }
    let keys = if key_files.current.is_some() || std::env::var_os("CREDENTIALS_DIRECTORY").is_some()
    {
        Some(key_files.load()?)
    } else {
        None
    };
    let store = open_business_store(&data).await?;
    let port = std::env::var("KIRZNER_PORT")
        .unwrap_or_else(|_| "4317".into())
        .parse::<u16>()?;
    let allowed_origins = kirzner::http::parse_allowed_origins(
        &std::env::var("KIRZNER_ALLOWED_ORIGINS").unwrap_or_default(),
    )?;
    let frontend = frontend_dir(std::env::var_os("KIRZNER_FRONTEND_DIR"));
    if !frontend.join("index.html").is_file() {
        eprintln!(
            "Frontend build absent. Run npm --prefix frontend ci and npm --prefix frontend run build. The API is available."
        );
    }
    let credential_store = match keys {
        Some(keys) => Some(store.credential_database().open(keys).await?),
        None => None,
    };
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    println!("Kirzner ({}) http://127.0.0.1:{port}", store.backend());
    axum::serve(
        listener,
        router_with_credentials(
            AppState::new(store, data),
            frontend,
            allowed_origins,
            credential_store,
        ),
    )
    .await?;
    Ok(ExitCode::SUCCESS)
}

fn frontend_dir(configured: Option<OsString>) -> PathBuf {
    configured.map_or_else(|| PathBuf::from("frontend/dist"), PathBuf::from)
}

async fn open_business_store(data: &Path) -> Result<BusinessStore, Box<dyn std::error::Error>> {
    #[cfg(not(unix))]
    std::fs::create_dir_all(data)?;
    let url = format!("sqlite://{}", data.join("kirzner.sqlite3").display());
    Ok(BusinessStore::connect(&url).await?)
}

async fn open_credential_store(
    data: &Path,
    key_files: &KeyFiles,
) -> Result<credentials::Store, Box<dyn std::error::Error>> {
    let keys = key_files.load()?;
    let database = open_business_store(data).await?.credential_database();
    Ok(database.open(keys).await?)
}

async fn campaign_preflight(
    data: &Path,
    slug: &OsStr,
    options: &[OsString],
) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let slug = text(slug)?;
    if slug.starts_with('-') {
        return Err(usage().into());
    }
    let mut post = None;
    let mut json = false;
    let mut remaining = options;
    while !remaining.is_empty() {
        remaining = match remaining {
            [flag, rest @ ..] if flag == "--json" && !json => {
                json = true;
                rest
            }
            [flag, value, rest @ ..] if flag == "--post" && post.is_none() => {
                post = Some(text(value)?);
                rest
            }
            _ => return Err(usage().into()),
        };
    }
    let database = data.join("kirzner.sqlite3");
    let url = format!("sqlite://{}", database.display());
    let store = BusinessStore::connect_readonly(&url).await?;
    let report = store.campaign_store().preflight(slug, post, data).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{report}");
    }
    Ok(if report.has_blocking_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

#[derive(Debug, thiserror::Error)]
enum CredentialListError {
    #[error(
        "Could not load the configured master key. Check --master-key-file and any --master-key-previous-file for valid key contents, ownership, and private permissions."
    )]
    KeyFile,
    #[error(
        "Could not load a master key from systemd. Check LoadCredential=, the delivered key files in CREDENTIALS_DIRECTORY, and their contents and permissions, or pass --master-key-file for an interactive run."
    )]
    SystemdKey,
    #[error(
        "The loaded master keys do not match the workspace's active key. Check KIRZNER_DATA_DIR and the keys configured for that workspace, especially after rotation."
    )]
    KeyMismatch,
    #[error(
        "Could not access the credential database. Check KIRZNER_DATA_DIR and the database's ownership, permissions, and health."
    )]
    Storage,
    #[error("Could not write credential metadata. Check the output destination.")]
    Output,
}

impl From<credentials::Error> for CredentialListError {
    fn from(error: credentials::Error) -> Self {
        match error {
            credentials::Error::Key => Self::KeyMismatch,
            _ => Self::Storage,
        }
    }
}

async fn credentials_list(data: &Path, key_files: &KeyFiles) -> Result<(), CredentialListError> {
    let keys = key_files.load().map_err(|_| {
        if key_files.current.is_some() {
            CredentialListError::KeyFile
        } else {
            CredentialListError::SystemdKey
        }
    })?;
    let database = open_business_store(data)
        .await
        .map_err(|_| CredentialListError::Storage)?
        .credential_database();
    let store = database.open(keys).await?;
    let entries = store.list().await?;
    let json = serde_json::to_string_pretty(&entries).map_err(|_| CredentialListError::Output)?;
    writeln!(io::stdout().lock(), "{json}").map_err(|_| CredentialListError::Output)
}

async fn import_dev_key(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    use credentials::Error;

    let flags = flags_optional(args, &[], &["--account-id", "--expected-username"])?;
    let account_id = flags
        .get("--account-id")
        .map(|value| text(value)?.parse().map_err(|_| usage()))
        .transpose()?;
    let expected_username = flags
        .get("--expected-username")
        .map(|value| text(value))
        .transpose()?;
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Err("Supply the DEV key via private stdin".into());
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    const LIMIT: u64 = 4096;
    stdin
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Invalid)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid.into());
    }
    let token = std::str::from_utf8(&bytes)
        .map_err(|_| Error::Invalid)?
        .trim_end_matches(['\r', '\n']);
    let keys = key_files.load()?;
    let key = publish::VerifiedDevKey::verify(token, account_id, expected_username).await?;
    let database = open_business_store(data)
        .await
        .map_err(|_| Error::Database)?
        .credential_database();
    let store = database.open(keys).await?;
    let credential = store.save_dev_key(&key).await?;
    let output = if account_id.is_some() {
        serde_json::to_string_pretty(&credential).map_err(|_| CredentialListError::Output)?
    } else {
        key.username().to_owned()
    };
    writeln!(io::stdout().lock(), "{output}").map_err(|_| CredentialListError::Output)?;
    Ok(())
}

async fn credentials_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    use credentials::{
        Actor,
        auth::{Capability, Scope},
        providers::LiveVerifier,
    };
    eprintln!("Kirzner data directory: {}", data.display());
    match args {
        [verb, args @ ..] if verb == "import-browser-session" => {
            let flags = flags_optional(args, &["--provider", "--account"], &["--file"])?;
            let provider = browser_runner::platform(text(flags["--provider"])?)?;
            let account = text(flags["--account"])?;
            let mut bytes = zeroize::Zeroizing::new(Vec::new());
            let limit = credentials::STORAGE_STATE_LIMIT as u64 + 1;
            if let Some(path) = flags.get("--file") {
                std::fs::File::open(path)
                    .and_then(|file| file.take(limit).read_to_end(&mut bytes))
                    .map_err(|_| credentials::Error::Invalid)?;
            } else {
                let stdin = io::stdin();
                if stdin.is_terminal() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Supply Playwright storageState via piped stdin or --file",
                    )
                    .into());
                }
                stdin
                    .lock()
                    .take(limit)
                    .read_to_end(&mut bytes)
                    .map_err(|_| credentials::Error::Invalid)?;
            }
            let store = open_credential_store(data, key_files).await?;
            let credential = store
                .import_browser_session(&Actor::system(), provider, account, &bytes)
                .await?;
            if flags.contains_key("--file") {
                eprintln!("Remove the plaintext storageState source after verifying the import.");
            }
            println!("{}", serde_json::to_string_pretty(&credential)?);
        }
        [verb, args @ ..] if verb == "import-linkedin-app" || verb == "import-x-app" => {
            let flags = flags_optional(args, &[], &["--file"])?;
            let mut bytes = zeroize::Zeroizing::new(Vec::new());
            const LIMIT: u64 = 64 * 1024;
            if let Some(path) = flags.get("--file") {
                std::fs::File::open(path)?
                    .take(LIMIT + 1)
                    .read_to_end(&mut bytes)?;
            } else {
                let stdin = io::stdin();
                if stdin.is_terminal() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Supply OAuth app JSON via piped stdin or --file",
                    )
                    .into());
                }
                stdin.lock().take(LIMIT + 1).read_to_end(&mut bytes)?;
            }
            if bytes.len() as u64 > LIMIT {
                return Err(credentials::Error::Invalid.into());
            }
            let store = open_credential_store(data, key_files).await?;
            let actor = Actor::system();
            let app = if verb == "import-x-app" {
                store.import_x_app(&actor, &bytes).await?
            } else {
                store.import_linkedin_app(&actor, &bytes).await?
            };
            println!("{}", serde_json::to_string_pretty(&app)?);
        }
        [verb, args @ ..] if verb == "issue-token" => {
            let flags = flags_optional(args, &["--scope", "--actor"], &["--capabilities"])?;
            let scope = Scope::parse(text(flags["--scope"])?)?;
            let actor = text(flags["--actor"])?;
            let capabilities = flags
                .get("--capabilities")
                .map(|value| {
                    text(value)?
                        .split(',')
                        .map(Capability::parse)
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| usage())
                })
                .transpose()?
                .unwrap_or_default();
            let database = open_business_store(data).await?.credential_database();
            let token = database.issue_token(scope, actor, &capabilities).await?;
            println!("{}", token.as_str());
        }
        [verb] if verb == "import-env" || verb == "rotate-kek" => {
            let keys = key_files.load()?;
            let database = open_business_store(data).await?.credential_database();
            let store = database.open(keys).await?;
            if verb == "rotate-kek" {
                store.rotate_kek(&Actor::system()).await?;
                println!("Credential master key rotation verified");
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&store.import_env(&LiveVerifier).await?)?
                );
            }
        }
        _ => return Err(usage().into()),
    }
    Ok(())
}

fn default_data_dir(
    configured: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> PathBuf {
    let has_path = |path: &OsString| path.to_str().is_none_or(|path| !path.trim().is_empty());
    if let Some(configured) = configured.filter(has_path) {
        return PathBuf::from(configured);
    }
    if let Some(xdg_data_home) = xdg_data_home.filter(has_path) {
        return PathBuf::from(xdg_data_home).join("kirzner");
    }
    if let Some(home) = home.filter(has_path) {
        return PathBuf::from(home).join(".local/share/kirzner");
    }
    PathBuf::from("data")
}

#[cfg(unix)]
#[derive(Default)]
struct BrowserFlags<'a> {
    values: BTreeMap<&'a str, &'a OsStr>,
    images: Vec<PathBuf>,
    allow_draft: bool,
    allow_held: bool,
}

#[cfg(unix)]
impl<'a> BrowserFlags<'a> {
    fn parse(mut args: &'a [OsString]) -> io::Result<Self> {
        let mut flags = Self::default();
        while let Some((flag, rest)) = args.split_first() {
            args = rest;
            match text(flag)? {
                "--allow-draft" if !flags.allow_draft => flags.allow_draft = true,
                "--allow-held" if !flags.allow_held => flags.allow_held = true,
                key @ ("--campaign" | "--post" | "--channel" | "--platform" | "--credential"
                | "--title" | "--body" | "--image" | "--approval-hash") => {
                    let (value, rest) = args.split_first().ok_or_else(usage)?;
                    args = rest;
                    if key == "--image" {
                        flags.images.push(std::path::absolute(value)?);
                    } else if flags.values.insert(key, value).is_some() {
                        return Err(usage());
                    }
                }
                _ => return Err(usage()),
            }
        }
        Ok(flags)
    }

    fn get(&self, key: &str) -> io::Result<Option<&'a str>> {
        self.values.get(key).copied().map(text).transpose()
    }

    fn require(&self, key: &str) -> io::Result<&'a str> {
        self.get(key)?.ok_or_else(usage)
    }

    fn campaign_provider(
        &self,
    ) -> Result<Option<credentials::Provider>, Box<dyn std::error::Error>> {
        let provider = self
            .get("--channel")?
            .map(|channel| match channel {
                "wechat" => Ok(credentials::Provider::WechatOa),
                channel => browser_runner::platform(channel),
            })
            .transpose()?;
        Ok(provider)
    }
}

#[cfg(unix)]
async fn browser_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let flags = BrowserFlags::parse(args)?;
    let approved = flags.get("--approval-hash")?;
    let has_inline = flags.values.contains_key("--title")
        || flags.values.contains_key("--body")
        || !flags.images.is_empty();

    if let Some(campaign) = flags.get("--campaign")? {
        if has_inline || flags.values.contains_key("--platform") {
            return Err(usage().into());
        }
        let post = flags.require("--post")?;
        let provider = flags.campaign_provider()?;
        let credential = flags.get("--credential")?;
        let mut keys = approved.map(|_| key_files.load()).transpose()?;
        let business = open_business_store(data).await?;
        let database = business.credential_database();
        let (provider, credential_id, mut store) = match (provider, credential) {
            (Some(provider), Some(id)) => (provider, id.to_owned(), None),
            (provider, id) => {
                let keys = match keys.take() {
                    Some(keys) => keys,
                    None => key_files.load()?,
                };
                let store = database.open(keys).await?;
                let (provider, credential_id) =
                    campaign_browser_credential(&store, provider, id).await?;
                (provider, credential_id, Some(store))
            }
        };
        let draft = business
            .campaign_store()
            .prefill_draft(
                campaign,
                post,
                provider,
                data,
                flags.allow_draft,
                flags.allow_held,
            )
            .await?;
        if let Some(keys) = keys {
            store = Some(database.open(keys).await?);
        }
        return prefill_browser_draft(
            data,
            provider,
            &credential_id,
            &draft,
            approved,
            store,
            key_files,
        )
        .await;
    }

    if flags.allow_draft || flags.allow_held || flags.values.contains_key("--channel") {
        return Err(usage().into());
    }
    let provider = browser_runner::platform(flags.require("--platform")?)?;
    let credential_id = flags.require("--credential")?;
    if has_inline {
        if flags.values.contains_key("--post") {
            return Err(usage().into());
        }
        let draft = browser_runner::Draft {
            title: flags.require("--title")?.into(),
            body: flags.require("--body")?.into(),
            tags: Vec::new(),
            images: flags.images,
        };
        return prefill_browser_draft(
            data,
            provider,
            credential_id,
            &draft,
            approved,
            None,
            key_files,
        )
        .await;
    }

    let post_path = Path::new(flags.values.get("--post").copied().ok_or_else(usage)?);
    let Some(approval_hash) = approved else {
        let draft = browser_runner::Draft::read(post_path)?;
        let base = post_path
            .parent()
            .ok_or(browser_runner::Error::InvalidDraft)?;
        println!(
            "{}",
            browser_runner::approval_hash(provider, credential_id, &draft, base)?
        );
        return Ok(());
    };
    let store = open_credential_store(data, key_files).await?;
    run_browser(
        browser_runner::Prefill {
            data_dir: data,
            provider,
            credential_id,
            post_path,
            approval_hash,
        },
        &store,
    )
    .await
}

#[cfg(unix)]
async fn campaign_browser_credential(
    store: &credentials::Store,
    provider: Option<credentials::Provider>,
    id: Option<&str>,
) -> Result<(credentials::Provider, String), Box<dyn std::error::Error>> {
    if let Some(id) = id {
        let credential = store.get(id).await?;
        return Ok((
            browser_runner::platform(&credential.provider)?,
            credential.id,
        ));
    }
    let credentials = store.list().await?;
    let mut matches = credentials.into_iter().filter(|credential| {
        credential.kind == "browser_session"
            && matches!(credential.status.as_str(), "valid" | "expiring")
            && credential.current_version.is_some()
            && provider.is_none_or(|provider| credential.provider == provider.as_str())
    });
    let credential = matches.next().ok_or(
        "No active browser session matches. Import a browser session or supply --credential.",
    )?;
    if matches.next().is_some() {
        return Err(if provider.is_some() {
            "Multiple browser sessions match this channel. Supply --credential."
        } else {
            "Multiple browser sessions match. Supply --channel or --credential."
        }
        .into());
    }
    Ok((
        browser_runner::platform(&credential.provider)?,
        credential.id,
    ))
}

#[cfg(unix)]
async fn prefill_browser_draft(
    data: &Path,
    provider: credentials::Provider,
    credential_id: &str,
    draft: &browser_runner::Draft,
    approved: Option<&str>,
    store: Option<credentials::Store>,
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(approval_hash) = approved else {
        println!(
            "{}",
            browser_runner::approval_hash(provider, credential_id, draft, Path::new("."))?
        );
        return Ok(());
    };
    let post = TempBrowserDraft::write(draft)?;
    let store = match store {
        Some(store) => store,
        None => open_credential_store(data, key_files).await?,
    };
    run_browser(
        browser_runner::Prefill {
            data_dir: data,
            provider,
            credential_id,
            post_path: &post.0,
            approval_hash,
        },
        &store,
    )
    .await
}

#[cfg(unix)]
async fn run_browser(
    request: browser_runner::Prefill<'_>,
    store: &credentials::Store,
) -> Result<(), Box<dyn std::error::Error>> {
    use io::Write;

    browser_runner::Runner::default()
        .run(store, &credentials::Actor::system(), request, |receipt| {
            let mut out = io::stdout().lock();
            serde_json::to_writer(&mut out, receipt)?;
            writeln!(out)?;
            out.flush()
        })
        .await?;
    Ok(())
}

#[cfg(unix)]
struct TempBrowserDraft(PathBuf);

#[cfg(unix)]
impl TempBrowserDraft {
    fn write(draft: &browser_runner::Draft) -> io::Result<Self> {
        use std::{
            fs::OpenOptions,
            os::unix::fs::OpenOptionsExt,
            time::{SystemTime, UNIX_EPOCH},
        };

        #[derive(serde::Serialize)]
        struct DraftFile<'a> {
            title: &'a str,
            body: &'a str,
            tags: &'a [String],
            images: &'a [PathBuf],
        }

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kirzner-prefill-{}-{nonce}.json",
            std::process::id()
        ));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let temp = Self(path);
        serde_json::to_writer(
            file,
            &DraftFile {
                title: &draft.title,
                body: &draft.body,
                tags: &draft.tags,
                images: &draft.images,
            },
        )?;
        Ok(temp)
    }
}

#[cfg(unix)]
impl Drop for TempBrowserDraft {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn linkedin_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let flags = flags_optional(
        args,
        &["--credential", "--post"],
        &["--approval-hash", "--api-version"],
    )?;
    let credential = text(flags["--credential"])?;
    let path = Path::new(flags["--post"]);
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 1024 * 1024 {
        return Err(credentials::Error::Invalid.into());
    }
    let mut post: linkedin::Post =
        serde_json::from_slice(&bytes).map_err(|_| credentials::Error::Invalid)?;
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    for image in &mut post.images {
        image.path = directory.join(&image.path);
    }
    if let Some(hash) = flags.get("--approval-hash") {
        let hash = text(hash)?;
        let mut linkedin = linkedin::LinkedIn::live()?;
        if let Some(version) = flags.get("--api-version") {
            linkedin = linkedin.with_version(text(version)?)?;
        }
        let store = open_credential_store(data, key_files).await?;
        let receipt = linkedin
            .publish(
                &store,
                &credentials::Actor::system(),
                credential,
                &post,
                hash,
            )
            .await?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    } else {
        println!("{}", linkedin::approval_hash(credential, &post)?);
    }
    Ok(())
}

struct PublishPostFlags<'a> {
    post: &'a OsStr,
    campaign: Option<&'a str>,
    credential: Option<&'a str>,
    hash: Option<&'a str>,
    reply_to: Option<&'a str>,
    allow_draft: bool,
    allow_held: bool,
}

impl<'a> PublishPostFlags<'a> {
    fn bluesky(args: &'a [OsString]) -> io::Result<(Self, &'a str)> {
        let flags = Self::parse(args)?;
        let campaign = flags.campaign.ok_or_else(usage)?;
        if flags.reply_to.is_some() {
            return Err(usage());
        }
        Ok((flags, campaign))
    }

    fn parse(mut args: &'a [OsString]) -> io::Result<Self> {
        let mut values = BTreeMap::new();
        let mut allow_draft = false;
        let mut allow_held = false;
        while let [flag, rest @ ..] = args {
            let key = text(flag)?;
            args = match (key, rest) {
                ("--allow-draft", rest) if !allow_draft => {
                    allow_draft = true;
                    rest
                }
                ("--allow-held", rest) if !allow_held => {
                    allow_held = true;
                    rest
                }
                (
                    "--campaign" | "--credential" | "--post" | "--reply-to" | "--approval-hash",
                    [value, rest @ ..],
                ) if !value.as_encoded_bytes().starts_with(b"-") => {
                    if values.insert(key, value.as_os_str()).is_some() {
                        return Err(usage());
                    }
                    rest
                }
                _ => return Err(usage()),
            };
        }
        let get = |key| values.get(key).copied().map(text).transpose();
        let post = *values.get("--post").ok_or_else(usage)?;
        let campaign = get("--campaign")?;
        let credential = get("--credential")?;
        let reply_to = get("--reply-to")?;
        if campaign.is_none()
            && (credential.is_none() || allow_draft || allow_held || reply_to.is_some())
        {
            return Err(usage());
        }
        Ok(Self {
            post,
            campaign,
            credential,
            hash: get("--approval-hash")?,
            reply_to,
            allow_draft,
            allow_held,
        })
    }
}

async fn x_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let flags = PublishPostFlags::parse(args)?;
    if let Some(campaign) = flags.campaign {
        let post_slug = text(flags.post)?;
        let keys = flags.hash.map(|_| key_files.load()).transpose()?;
        let business = open_business_store(data).await?;
        let campaigns = business.campaign_store();
        let post = campaigns
            .resolve_x_post(
                campaign,
                post_slug,
                data,
                flags.allow_draft,
                flags.allow_held,
                flags.reply_to.map(str::to_owned),
            )
            .await
            .map_err(|error| error.to_string())?;
        let keys = match keys {
            Some(keys) => keys,
            None => key_files.load()?,
        };
        let store = business.credential_database().open(keys).await?;
        let credential = campaigns_track::x_campaign_credential(&store, flags.credential)
            .await
            .map_err(|error| error.to_string())?;
        if let Some(hash) = flags.hash {
            let receipt = campaigns
                .publish_x(
                    &x::X::live()?,
                    &store,
                    &credentials::Actor::system(),
                    &credential,
                    post,
                    hash,
                )
                .await
                .map_err(|error| error.to_string())?;
            println!("{}", serde_json::to_string_pretty(&receipt)?);
        } else {
            println!("{}", x::approval_hash(&credential, post.publication())?);
        }
        return Ok(());
    }
    let credential = flags.credential.ok_or_else(usage)?;
    let path = Path::new(flags.post);
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 1024 * 1024 {
        return Err(credentials::Error::Invalid.into());
    }
    let mut publication: x::Publication =
        serde_json::from_slice(&bytes).map_err(|_| credentials::Error::Invalid)?;
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    for image in publication
        .posts
        .iter_mut()
        .flat_map(|post| &mut post.images)
    {
        image.path = directory.join(&image.path);
    }
    if let Some(hash) = flags.hash {
        let store = open_credential_store(data, key_files).await?;
        let receipt = x::X::live()?
            .publish(
                &store,
                &credentials::Actor::system(),
                credential,
                &publication,
                hash,
            )
            .await
            .map_err(|error| error.to_string())?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    } else {
        println!("{}", x::approval_hash(credential, &publication)?);
    }
    Ok(())
}

async fn bluesky_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    if args.iter().any(|arg| {
        matches!(
            arg.to_str(),
            Some("--reply-cid" | "--root-uri" | "--root-cid" | "--text")
        )
    }) {
        return bluesky_external_reply_cli(data, args, key_files).await;
    }
    let (flags, campaign) = PublishPostFlags::bluesky(args)?;
    let post_slug = text(flags.post)?;
    let (business, approved) = if let Some(hash) = flags.hash {
        let keys = key_files.load()?;
        (open_business_store(data).await?, Some((hash, keys)))
    } else {
        let url = format!("sqlite://{}", data.join("kirzner.sqlite3").display());
        (BusinessStore::connect_readonly(&url).await?, None)
    };
    let campaigns = business.campaign_store();
    let database = business.credential_database();
    let post = campaigns
        .resolve_bluesky_post(
            campaign,
            post_slug,
            data,
            flags.allow_draft,
            flags.allow_held,
        )
        .await
        .map_err(|error| error.to_string())?;
    let credential = campaigns_track::bluesky_campaign_credential(&database, flags.credential)
        .await
        .map_err(|error| error.to_string())?;
    if let Some((hash, keys)) = approved {
        let receipt = campaigns
            .publish_bluesky(
                &database,
                &credentials::Actor::system(),
                &credential,
                post,
                hash,
                || Ok(keys),
            )
            .await
            .map_err(|error| error.to_string())?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    } else {
        println!("{}", post.approval_hash(&credential)?);
    }
    Ok(())
}

struct ExternalReplyFlags<'a> {
    parent_uri: &'a str,
    parent_cid: &'a str,
    root_uri: Option<&'a str>,
    root_cid: Option<&'a str>,
    text: &'a str,
    credential: Option<&'a str>,
    hash: Option<&'a str>,
}

impl<'a> ExternalReplyFlags<'a> {
    fn parse(args: &'a [OsString]) -> io::Result<Self> {
        let mut values = BTreeMap::new();
        let mut index = 0;
        while index < args.len() {
            let key = text(&args[index])?;
            if ![
                "--reply-to",
                "--reply-cid",
                "--root-uri",
                "--root-cid",
                "--text",
                "--credential",
                "--approval-hash",
            ]
            .contains(&key)
                || values.contains_key(key)
                || index + 1 >= args.len()
            {
                return Err(usage());
            }
            let value = text(&args[index + 1])?;
            if value.is_empty() || (key != "--text" && value.starts_with('-')) {
                return Err(usage());
            }
            values.insert(key, value);
            index += 2;
        }
        let root_uri = values.get("--root-uri").copied();
        let root_cid = values.get("--root-cid").copied();
        if root_uri.is_some() != root_cid.is_some() {
            return Err(usage());
        }
        Ok(Self {
            parent_uri: *values.get("--reply-to").ok_or_else(usage)?,
            parent_cid: *values.get("--reply-cid").ok_or_else(usage)?,
            root_uri,
            root_cid,
            text: *values.get("--text").ok_or_else(usage)?,
            credential: values.get("--credential").copied(),
            hash: values.get("--approval-hash").copied(),
        })
    }
}

async fn bluesky_external_reply_cli(
    data: &Path,
    args: &[OsString],
    key_files: &KeyFiles,
) -> Result<(), Box<dyn std::error::Error>> {
    let flags = ExternalReplyFlags::parse(args)?;
    let parent = campaign::StrongRef {
        uri: flags.parent_uri.to_owned(),
        cid: flags.parent_cid.to_owned(),
    };
    let root = match (flags.root_uri, flags.root_cid) {
        (Some(uri), Some(cid)) => campaign::StrongRef {
            uri: uri.to_owned(),
            cid: cid.to_owned(),
        },
        _ => parent.clone(),
    };
    let reply = campaign::BlueskyReply { root, parent };
    let (business, approved) = if let Some(hash) = flags.hash {
        let keys = key_files.load()?;
        (open_business_store(data).await?, Some((hash, keys)))
    } else {
        let url = format!("sqlite://{}", data.join("kirzner.sqlite3").display());
        (BusinessStore::connect_readonly(&url).await?, None)
    };
    let database = business.credential_database();
    let credential =
        campaigns_track::bluesky_campaign_credential(&database, flags.credential).await?;
    let hash = campaigns_track::bluesky_reply_approval_hash(&credential, &reply, flags.text)?;
    if let Some((expected, keys)) = approved {
        let receipt = campaigns_track::publish_bluesky_reply(
            &database,
            &credentials::Actor::system(),
            &credential,
            reply,
            flags.text,
            expected,
            || Ok(keys),
        )
        .await?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    } else {
        println!("{hash}");
    }
    Ok(())
}

fn print_package(result: publish::Packaged) {
    println!(
        "{} {} {}",
        result.attempt_id,
        result.digest,
        result.path.display()
    );
}

fn print_publish_status(
    workspace: Option<&kirzner::model::Workspace>,
    experiment_id: Option<&str>,
    attempt_id: Option<&str>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let attempts = workspace.map_or_else(Vec::new, |workspace| {
        publish::status(workspace, experiment_id, attempt_id)
    });
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "attempts": attempts }))?
        );
    } else if attempts.is_empty() {
        println!("No publish packages found.");
    } else {
        for attempt in attempts {
            let (kind, content_id) = match attempt.video_id.as_deref() {
                Some(video_id) => ("video", video_id),
                None => (
                    "article",
                    attempt.article_id.as_deref().unwrap_or("unknown"),
                ),
            };
            println!(
                "{} experiment={} platform={} {kind}={content_id} proposal_version={} current_proposal_version={} stale={} state={} unresolved_unknown={} event_count={} draft_id={} draft_url={} public_url={}",
                attempt.attempt_id,
                attempt.experiment_id.as_deref().unwrap_or("unknown"),
                attempt.platform.as_deref().unwrap_or("unknown"),
                attempt
                    .proposal_version
                    .map_or_else(|| "unknown".into(), |version| version.to_string()),
                attempt
                    .current_proposal_version
                    .map_or_else(|| "unknown".into(), |version| version.to_string()),
                attempt.stale,
                attempt.state,
                attempt.unresolved_unknown,
                attempt.event_count,
                attempt.draft_id.as_deref().unwrap_or("-"),
                attempt.draft_url.as_deref().unwrap_or("-"),
                attempt.public_url.as_deref().unwrap_or("-"),
            );
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn data_directory_precedence_and_fallback() {
        assert_eq!(
            default_data_dir(
                Some(OsString::from("override")),
                Some("/xdg".into()),
                Some("/home/test".into())
            ),
            PathBuf::from("override")
        );
        assert_eq!(
            default_data_dir(None, Some("/xdg".into()), Some("/home/test".into())),
            PathBuf::from("/xdg/kirzner")
        );
        assert_eq!(
            default_data_dir(None, None, Some("/home/test".into())),
            PathBuf::from("/home/test/.local/share/kirzner")
        );
        assert_eq!(
            default_data_dir(None, Some(OsString::new()), Some("/home/test".into())),
            PathBuf::from("/home/test/.local/share/kirzner")
        );
        assert_eq!(
            default_data_dir(
                Some(OsString::new()),
                Some("/xdg".into()),
                Some("/home/test".into())
            ),
            PathBuf::from("/xdg/kirzner")
        );
        assert_eq!(default_data_dir(None, None, None), PathBuf::from("data"));
        assert_eq!(
            default_data_dir(Some("  ".into()), Some("\t".into()), Some(" ".into())),
            PathBuf::from("data")
        );
    }

    #[test]
    fn frontend_dir_uses_staged_override_and_preserves_default() {
        assert_eq!(frontend_dir(None), PathBuf::from("frontend/dist"));
        assert_eq!(
            frontend_dir(Some(OsString::from("/tmp/release/dist"))),
            PathBuf::from("/tmp/release/dist")
        );
    }

    use credentials::{
        Actor, Provider,
        crypto::{Keys, MasterKey},
    };

    #[test]
    fn x_publish_flags_validate_file_and_campaign_modes() {
        let file = [
            "--credential",
            "member",
            "--post",
            "publication.json",
            "--approval-hash",
            "hash",
        ]
        .map(OsString::from);
        let flags = PublishPostFlags::parse(&file).unwrap();
        assert_eq!(flags.campaign, None);
        assert_eq!(flags.post, OsStr::new("publication.json"));
        assert_eq!(flags.credential, Some("member"));
        assert_eq!(flags.hash, Some("hash"));

        let campaign = [
            "--allow-held",
            "--campaign",
            "warmup",
            "--post",
            "post",
            "--allow-draft",
            "--reply-to",
            "42",
        ]
        .map(OsString::from);
        let flags = PublishPostFlags::parse(&campaign).unwrap();
        assert_eq!(flags.campaign, Some("warmup"));
        assert_eq!(flags.post, OsStr::new("post"));
        assert_eq!(flags.credential, None);
        assert_eq!(flags.reply_to, Some("42"));
        assert!(flags.allow_held && flags.allow_draft);

        for extra in [
            &["--allow-draft"][..],
            &["--allow-held"],
            &["--reply-to", "42"],
            &["--surprise", "value"],
            &["--post", "another.json"],
        ] {
            let mut args = file.to_vec();
            args.extend(extra.iter().copied().map(OsString::from));
            assert!(PublishPostFlags::parse(&args).is_err(), "{args:?}");
        }
        for args in [
            ["--campaign", "-warmup", "--post", "post"],
            ["--campaign", "warmup", "--post", "-post"],
            ["--credential", "member", "--post", "--allow-held"],
        ] {
            assert!(PublishPostFlags::parse(&args.map(OsString::from)).is_err());
        }
        let mut duplicate = campaign.to_vec();
        duplicate.push(OsString::from("--allow-held"));
        assert!(PublishPostFlags::parse(&duplicate).is_err());
    }

    #[test]
    fn bluesky_flags_require_campaign_and_post_and_allow_only_supported_options() {
        let args = [
            "--allow-held",
            "--campaign",
            "campaign",
            "--post",
            "post",
            "--allow-draft",
            "--credential",
            "credential",
            "--approval-hash",
            "hash",
        ]
        .map(OsString::from);
        let (flags, campaign) = PublishPostFlags::bluesky(&args).unwrap();
        assert_eq!(campaign, "campaign");
        assert_eq!(flags.post, OsStr::new("post"));
        assert_eq!(flags.credential, Some("credential"));
        assert_eq!(flags.hash, Some("hash"));
        assert!(flags.allow_draft && flags.allow_held);

        for args in [
            &["--campaign", "campaign"][..],
            &["--credential", "credential", "--post", "post"],
            &["--campaign", "-campaign", "--post", "post"],
            &["--campaign", "campaign", "--post", "--allow-draft"],
            &[
                "--campaign",
                "campaign",
                "--post",
                "post",
                "--reply-to",
                "42",
            ],
            &["--campaign", "campaign", "--post", "post", "--unknown"],
            &[
                "--campaign",
                "campaign",
                "--post",
                "post",
                "--post",
                "other",
            ],
            &[
                "--campaign",
                "campaign",
                "--post",
                "post",
                "--allow-held",
                "--allow-held",
            ],
        ] {
            let args: Vec<_> = args.iter().copied().map(OsString::from).collect();
            assert!(PublishPostFlags::bluesky(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn external_bluesky_reply_flags_require_refs_text_and_paired_root() {
        let valid = [
            "--reply-to",
            "at://did:plc:abc/app.bsky.feed.post/234567abcdefgh",
            "--reply-cid",
            &format!("b{}", "a".repeat(58)),
            "--text",
            "-reply text",
        ];
        let valid = valid.map(OsString::from);
        let parsed = ExternalReplyFlags::parse(&valid).unwrap();
        assert_eq!(parsed.text, "-reply text");
        assert!(parsed.root_uri.is_none() && parsed.root_cid.is_none());
        for invalid in [
            vec![
                "--reply-to",
                "at://did:plc:abc/app.bsky.feed.post/234567abcdefgh",
                "--text",
                "hello",
            ],
            vec![
                "--reply-to",
                "parent",
                "--reply-cid",
                "cid",
                "--root-uri",
                "root",
                "--text",
                "hello",
            ],
            vec![
                "--campaign",
                "c",
                "--reply-to",
                "parent",
                "--reply-cid",
                "cid",
                "--text",
                "hello",
            ],
        ] {
            assert!(
                ExternalReplyFlags::parse(
                    &invalid.into_iter().map(OsString::from).collect::<Vec<_>>()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn campaign_channel_accepts_wechat_alias() {
        for channel in ["wechat", "wechat_oa"] {
            let args = ["--channel", channel].map(OsString::from);
            let flags = BrowserFlags::parse(&args).unwrap();
            assert_eq!(flags.campaign_provider().unwrap(), Some(Provider::WechatOa));
        }
    }

    #[tokio::test]
    async fn campaign_credential_requires_a_unique_active_session_or_explicit_id() {
        let key = MasterKey::parse(&"01".repeat(32)).unwrap();
        let store = BusinessStore::connect("sqlite::memory:")
            .await
            .unwrap()
            .credential_database()
            .open(Keys::new(key, None).unwrap())
            .await
            .unwrap();
        let provider = Some(Provider::Zhihu);
        let actor = Actor::system();
        let session = br#"{
            "cookies":[{"name":"synthetic","value":"fixture","domain":".zhihu.com",
                "path":"/","expires":-1,"httpOnly":true,"secure":true,"sameSite":"Lax"}],
            "origins":[]
        }"#;
        let empty = campaign_browser_credential(&store, provider, None)
            .await
            .unwrap_err();
        assert!(empty.to_string().contains("No active browser session"));

        let first = store
            .import_browser_session(&actor, Provider::Zhihu, "first", session)
            .await
            .unwrap();
        let select = || campaign_browser_credential(&store, provider, None);
        assert_eq!(select().await.unwrap(), (Provider::Zhihu, first.id.clone()));

        let second = store
            .import_browser_session(&actor, Provider::Zhihu, "second", session)
            .await
            .unwrap();
        assert!(
            select()
                .await
                .unwrap_err()
                .to_string()
                .contains("Multiple browser sessions")
        );
        let inferred = campaign_browser_credential(&store, None, Some(&second.id))
            .await
            .unwrap();
        assert_eq!(inferred, (Provider::Zhihu, second.id.clone()));

        store.revoke(&actor, &second.id).await.unwrap();
        assert_eq!(select().await.unwrap(), (Provider::Zhihu, first.id));
    }

    #[test]
    fn browser_flags_keep_inline_values_and_image_order() {
        let args = [
            "--body",
            "--allow-held",
            "--image",
            "second.png",
            "--image",
            "first.png",
            "--allow-draft",
        ]
        .map(OsString::from);
        let flags = BrowserFlags::parse(&args).unwrap();
        assert_eq!(flags.get("--body").unwrap(), Some("--allow-held"));
        assert!(!flags.allow_held);
        assert!(flags.allow_draft);
        assert_eq!(
            flags.images,
            ["second.png", "first.png"].map(|path| std::path::absolute(path).unwrap())
        );
    }
}
