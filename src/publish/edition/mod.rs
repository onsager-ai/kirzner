//! Deterministic, offline HTML exports of exact article editions.
mod markdown;
mod page;

use super::{Asset, Result, invalid, is_digest, sha256};
use crate::campaigns_track::{image_header, read_image};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path},
};
use url::Url;

pub const RENDERER_VERSION: &str = "kirzner-article-html/1";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ExportProfile {
    #[serde(rename = "wechat_oa/1")]
    WechatOa,
    #[serde(rename = "x_article/1")]
    XArticle,
}

impl ExportProfile {
    pub fn platform(self) -> &'static str {
        match self {
            Self::WechatOa => "wechat_oa",
            Self::XArticle => "x_article",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    En,
    Zh,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FigureTheme {
    Light,
    Dark,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPlan {
    pub renderer: String,
    pub profile: ExportProfile,
    pub edition: String,
    pub locale: Locale,
    pub source_sha256: String,
    #[serde(default)]
    pub original_url: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub table_figures: bool,
    #[serde(default)]
    pub figure_theme: Option<FigureTheme>,
    #[serde(default)]
    pub wechat_links: BTreeMap<String, String>,
    pub images: ApprovedImages,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedImages {
    pub cover: Option<ImagePin>,
    /// One pin per emitted image, in article order.
    pub body: Vec<ImagePin>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImagePin {
    pub reference: String,
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Metadata {
    title: String,
    lang: Option<String>,
    author: Option<String>,
    authors: Option<serde_yaml::Value>,
    summary: Option<String>,
    description: Option<String>,
    wechat_digest: Option<String>,
    original_url: Option<String>,
    wechat_url: Option<String>,
    cover: Option<String>,
    wechat_cover: Option<String>,
    image: Option<String>,
}

/// A verified image for an exact placement in the generated article.
pub struct ExportImage {
    pub asset: Asset,
    pub reference: String,
    pub alt: String,
    pub bytes: Vec<u8>,
}

/// Size of the generated WeChat body fragment, before browser serialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct WechatBodySize {
    pub estimated_visible_characters: usize,
    pub html_bytes: usize,
}

impl WechatBodySize {
    pub const WARNING_ABOVE: usize = 20_000;

    fn measure(body: &str) -> Self {
        let article = scraper::Html::parse_fragment(body);
        let mut count = 0;
        let mut whitespace = false;
        for character in article.root_element().text().flat_map(str::chars) {
            if character.is_whitespace() {
                whitespace = count > 0;
            } else {
                count += 1 + usize::from(whitespace);
                whitespace = false;
            }
        }
        Self {
            estimated_visible_characters: count,
            html_bytes: body.len(),
        }
    }

    pub fn show_warning(self) -> bool {
        self.estimated_visible_characters > Self::WARNING_ABOVE
    }
}

pub struct ArticleExport {
    pub title: String,
    pub digest_text: String,
    pub markdown: String,
    pub body_html: String,
    pub copy_helper_html: String,
    pub wechat_body_size: Option<WechatBodySize>,
    pub manifest_json: Vec<u8>,
    pub cover: Option<ExportImage>,
    pub images: Vec<ExportImage>,
}

#[derive(Serialize)]
struct ImageReceipt<'a> {
    reference: &'a str,
    alt: &'a str,
    #[serde(flatten)]
    asset: &'a Asset,
}

impl<'a> From<&'a ExportImage> for ImageReceipt<'a> {
    fn from(image: &'a ExportImage) -> Self {
        Self {
            reference: &image.reference,
            alt: &image.alt,
            asset: &image.asset,
        }
    }
}

#[derive(Serialize)]
struct Receipt<'a> {
    renderer: &'a str,
    profile: ExportProfile,
    edition: &'a str,
    locale: Locale,
    source_sha256: &'a str,
    original_url: Option<&'a str>,
    table_figures: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    figure_theme: Option<FigureTheme>,
    wechat_links: &'a BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wechat_body_size: Option<WechatBodySize>,
    cover: Option<ImageReceipt<'a>>,
    body: Vec<ImageReceipt<'a>>,
}

/// Render an exact, SHA-256-pinned source. The caller supplies local image bytes
/// by approved file name. Each reference, slot, digest and raster container is
/// checked before any HTML leaves this function.
pub fn render(
    source: &[u8],
    plan: &ExportPlan,
    mut load: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<ArticleExport> {
    let edition_date = plan.edition.get(..10);
    if plan.renderer != RENDERER_VERSION
        || !edition_date.is_some_and(|date| {
            time::Date::parse(date, &time::format_description::well_known::Iso8601::DATE).is_ok()
        })
        || plan.edition.as_bytes().get(10) != Some(&b'-')
        || plan.edition.len() <= 11
        || !plan
            .edition
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(invalid(
            "Expected a supported renderer and exact dated edition",
        ));
    }
    if sha256(source) != plan.source_sha256 {
        return Err(invalid(
            "Edition source does not match its approved SHA-256",
        ));
    }
    let source = std::str::from_utf8(source)
        .map_err(|_| invalid("Edition source must be UTF-8"))?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let (metadata, body) = frontmatter(&source)?;
    if let Some(lang) = &metadata.lang
        && !lang.eq_ignore_ascii_case(match plan.locale {
            Locale::En => "en",
            Locale::Zh => "zh",
        })
        && !(plan.locale == Locale::Zh && lang.eq_ignore_ascii_case("zh-CN"))
    {
        return Err(invalid(
            "Frontmatter lang does not match the selected locale",
        ));
    }
    if let (Some(frontmatter), Some(configured)) = (&metadata.original_url, &plan.original_url)
        && frontmatter != configured
    {
        return Err(invalid(
            "original_url differs between frontmatter and the export plan",
        ));
    }
    let original = metadata
        .original_url
        .as_deref()
        .or(plan.original_url.as_deref())
        .map(|url| {
            web_url(url)
                .filter(|parsed| parsed.scheme() == "https")
                .ok_or_else(|| invalid("original_url must be an HTTPS URL"))
        })
        .transpose()?;
    let mut links = plan.wechat_links.clone();
    if let Some(target) = &metadata.wechat_url {
        if !wechat_url(target) {
            return Err(invalid("wechat_url must be a WeChat article URL"));
        }
        if let Some(original) = &original
            && links
                .insert(original.to_string(), target.clone())
                .is_some_and(|old| old != *target)
        {
            return Err(invalid(
                "wechat_url conflicts with an approved WeChat link mapping",
            ));
        }
    }
    for (reference, target) in &links {
        if reference.trim().is_empty() || !wechat_url(target) {
            return Err(invalid(
                "WeChat link mappings need a reference and a WeChat article URL",
            ));
        }
    }

    let cover_reference = match plan.profile {
        ExportProfile::WechatOa => metadata.wechat_cover.as_deref(),
        ExportProfile::XArticle => None,
    }
    .or(metadata.cover.as_deref())
    .or(metadata.image.as_deref());
    let cover = match (cover_reference, &plan.images.cover) {
        (Some(reference), Some(pin)) => {
            Some(verify_image(pin, reference, &metadata.title, 1, &mut load)?)
        }
        (None, None) => None,
        _ => {
            return Err(invalid(
                "Cover metadata and approved cover slot do not match",
            ));
        }
    };
    let markdown = markdown::prepare(body, plan)?;
    let mut images = Vec::new();
    let mut image = |reference: &str, alt: &str| {
        let index = images.len();
        let pin =
            plan.images.body.get(index).ok_or_else(|| {
                invalid(format!("Missing approved body image at slot {}", index + 1))
            })?;
        let verified = verify_image(
            pin,
            reference,
            alt,
            index + usize::from(cover.is_some()) + 1,
            &mut load,
        )?;
        let html = page::body_image(plan.profile, &verified, index + 1);
        images.push(verified);
        Ok(html)
    };
    let body_html = markdown::render(&markdown, plan, original.as_ref(), &links, &mut image)?;
    if images.len() != plan.images.body.len() {
        return Err(invalid(
            "Approved body image count differs from the rendered image count",
        ));
    }
    let digest_text = metadata
        .wechat_digest
        .as_deref()
        .or(metadata.summary.as_deref())
        .or(metadata.description.as_deref())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let author = plan.author.clone().unwrap_or_else(|| author(&metadata));
    let wechat_body_size =
        (plan.profile == ExportProfile::WechatOa).then(|| WechatBodySize::measure(&body_html));
    let copy_helper_html = page::helper(
        plan,
        &page::Metadata {
            title: &metadata.title,
            author: &author,
            digest: &digest_text,
            original: original.as_ref(),
            wechat_body_size,
        },
        cover.as_ref(),
        &images,
        &body_html,
    );
    let mut manifest_json = serde_json::to_vec_pretty(&Receipt {
        renderer: &plan.renderer,
        profile: plan.profile,
        edition: &plan.edition,
        locale: plan.locale,
        source_sha256: &plan.source_sha256,
        original_url: original.as_ref().map(Url::as_str),
        table_figures: plan.table_figures,
        figure_theme: plan.figure_theme,
        wechat_links: &links,
        wechat_body_size,
        cover: cover.as_ref().map(ImageReceipt::from),
        body: images.iter().map(ImageReceipt::from).collect(),
    })?;
    manifest_json.push(b'\n');
    Ok(ArticleExport {
        title: metadata.title,
        digest_text,
        markdown,
        body_html,
        copy_helper_html,
        wechat_body_size,
        manifest_json,
        cover,
        images,
    })
}

pub(super) fn read_local_image(plan_directory: &Path, name: &str) -> Result<Vec<u8>> {
    let relative = Path::new(name);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(invalid(
            "Approved image files must be relative to the export plan",
        ));
    }
    let directory = plan_directory.canonicalize()?;
    let path = directory.join(relative).canonicalize()?;
    if !path.starts_with(&directory) {
        return Err(invalid(
            "Approved image resolves outside the export plan directory",
        ));
    }
    Ok(read_image(&path)?)
}

pub(super) fn read_plan(path: &Path) -> Result<ExportPlan> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn frontmatter(source: &str) -> Result<(Metadata, &str)> {
    let rest = source
        .trim_start_matches('\u{feff}')
        .strip_prefix("---\n")
        .ok_or_else(|| invalid("Edition source needs YAML frontmatter"))?;
    let (yaml, body) = rest
        .split_once("\n---\n")
        .or_else(|| rest.strip_suffix("\n---").map(|yaml| (yaml, "")))
        .ok_or_else(|| invalid("Edition frontmatter needs a closing --- line"))?;
    let mut metadata: Metadata = serde_yaml::from_str(yaml)
        .map_err(|error| invalid(format!("Invalid frontmatter: {error}")))?;
    metadata.title = metadata.title.trim().into();
    if metadata.title.is_empty() {
        return Err(invalid("Edition frontmatter requires a title"));
    }
    Ok((metadata, body))
}

fn author(metadata: &Metadata) -> String {
    fn name(value: &serde_yaml::Value) -> Option<&str> {
        value.as_str().or_else(|| value.get("name")?.as_str())
    }
    if let Some(author) = &metadata.author {
        return author.clone();
    }
    metadata
        .authors
        .as_ref()
        .map_or_else(String::new, |authors| {
            if let Some(names) = authors.as_sequence() {
                names.iter().filter_map(name).collect::<Vec<_>>().join(", ")
            } else {
                name(authors).unwrap_or_default().into()
            }
        })
}

fn verify_image(
    pin: &ImagePin,
    reference: &str,
    alt: &str,
    order: usize,
    load: &mut impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<ExportImage> {
    if pin.reference != reference || !is_digest(&pin.sha256) {
        return Err(invalid(format!(
            "Invalid approved image reference or SHA-256 at slot {order}"
        )));
    }
    let bytes = load(&pin.file)?;
    if bytes.len() > 10 * 1024 * 1024 || sha256(&bytes) != pin.sha256 {
        return Err(invalid(format!(
            "Approved image bytes do not match at slot {order}"
        )));
    }
    let (media_type, _, _) = image_header(&bytes)
        .ok_or_else(|| invalid(format!("Expected PNG, JPEG or WebP at image slot {order}")))?;
    let extension = match media_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "webp",
    };
    Ok(ExportImage {
        asset: Asset {
            path: format!("assets/{order:03}.{extension}"),
            media_type: media_type.into(),
            bytes: bytes.len(),
            order,
            sha256: pin.sha256.clone(),
        },
        reference: reference.into(),
        alt: alt.into(),
        bytes,
    })
}

fn web_url(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && !text.contains('\\')
        && !text.chars().any(char::is_control))
    .then_some(url)
}

fn wechat_url(text: &str) -> bool {
    text.starts_with("https://mp.weixin.qq.com/")
        && web_url(text).is_some_and(|url| {
            url.host_str() == Some("mp.weixin.qq.com")
                && (url
                    .path()
                    .strip_prefix("/s/")
                    .is_some_and(|slug| !slug.is_empty())
                    || (url.path() == "/s" && url.query().is_some_and(|query| !query.is_empty())))
        })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
