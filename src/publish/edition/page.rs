use super::{ExportImage, ExportPlan, ExportProfile, Locale, WechatBodySize, escape};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use url::Url;

fn data_url(image: &ExportImage) -> String {
    format!(
        "data:{};base64,{}",
        image.asset.media_type,
        STANDARD.encode(&image.bytes)
    )
}

fn download(image: &ExportImage, label: &str) -> String {
    let filename = image.asset.path.rsplit('/').next().unwrap_or_default();
    format!(
        "<a download=\"{}\" href=\"{}\">{label}</a>",
        escape(filename),
        data_url(image),
    )
}

pub(super) fn body_image(profile: ExportProfile, image: &ExportImage, index: usize) -> String {
    if profile == ExportProfile::WechatOa {
        format!(
            "<img data-export-image=\"{index}\" src=\"{}\" alt=\"{}\" style=\"display:block;max-width:100%;height:auto;margin:6px auto;\"/>",
            data_url(image),
            escape(&image.alt),
        )
    } else {
        format!("<strong data-export-marker=\"{index}\">[IMAGE {index}]</strong>")
    }
}

pub(super) struct Metadata<'a> {
    pub title: &'a str,
    pub author: &'a str,
    pub digest: &'a str,
    pub original: Option<&'a Url>,
    pub wechat_body_size: Option<WechatBodySize>,
}

pub(super) fn helper(
    plan: &ExportPlan,
    metadata: &Metadata<'_>,
    cover: Option<&ExportImage>,
    images: &[ExportImage],
    body: &str,
) -> String {
    let Metadata {
        title,
        author,
        digest,
        original,
        wechat_body_size,
    } = metadata;
    let title = escape(title);
    let lang = match plan.locale {
        Locale::En => "en",
        Locale::Zh => "zh-CN",
    };
    let profile = match plan.profile {
        ExportProfile::WechatOa => "WeChat Official Account",
        ExportProfile::XArticle => "X Article",
    };
    let mut controls = String::new();
    let original_text = original.map_or_else(String::new, |url| escape(url.as_str()));
    let original_warning = if original.is_none() {
        "Original link is missing. Confirm the source URL before publishing."
    } else {
        "Set the original link separately in the editor if available."
    };
    write!(
        controls,
        "<p role=\"note\"><strong>{original_warning}</strong></p><dl>{}",
        field("Original link", "original", &original_text, "")
    )
    .unwrap();
    controls.push_str(&field("Title", "title", &title, ""));
    if plan.profile == ExportProfile::WechatOa {
        let count = digest.chars().count();
        let counter = format!(
            "<small id=\"digest-count\">{count}/120 characters{}</small>",
            if count > 120 {
                " · shorten before publishing"
            } else {
                ""
            }
        );
        controls.push_str(&field("Author", "author", &escape(author), ""));
        controls.push_str(&field("Digest", "digest", &escape(digest), &counter));
    }
    controls.push_str("</dl>");
    if let Some(size) = wechat_body_size {
        write!(
            controls,
            "<p id=\"wechat-body-size\">Estimated visible characters: {}. Article-body HTML: {} bytes.</p>\
             <p>Counts apply to the generated body only. The estimate counts Unicode characters in rendered text, folds whitespace and excludes image alt text. HTML bytes include UTF-8 markup and embedded body images.</p>",
            size.estimated_visible_characters,
            size.html_bytes,
        ).unwrap();
        if size.show_warning() {
            controls.push_str(
                "<p id=\"wechat-size-warning\" role=\"note\"><strong>Formatting check recommended.</strong> This body exceeds 20,000 estimated visible characters. Review the formatting in WeChat after you paste.</p>",
            );
        }
    }
    if let Some(cover) = cover {
        write!(controls,
            "<figure><img id=\"cover-preview\" src=\"{}\" alt=\"Cover preview\"><figcaption>{} <button type=\"button\" id=\"copy-cover\">Copy cover</button></figcaption></figure>",
            data_url(cover),
            download(cover, "Download cover"),
        ).unwrap();
    } else {
        controls.push_str("<p>No cover supplied.</p>");
    }
    if !images.is_empty() {
        let instruction = if plan.profile == ExportProfile::WechatOa {
            "Upload these images in the editor if the paste drops them."
        } else {
            "Upload each image at its marker, then delete the marker."
        };
        write!(controls, "<p>{instruction}</p><ol>").unwrap();
        for (index, image) in images.iter().enumerate() {
            write!(
                controls,
                "<li>{} {}</li>",
                download(image, &format!("Download image {}", index + 1)),
                escape(&image.alt),
            )
            .unwrap();
        }
        controls.push_str("</ol>");
    }
    let edition = escape(&plan.edition);
    let script_hash = STANDARD.encode(Sha256::digest(SCRIPT.as_bytes()));
    format!(
        r#"<!doctype html>
<html lang="{lang}" data-export-edition="{edition}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; script-src 'sha256-{script_hash}'; base-uri 'none'; form-action 'none'">
<title>{title} · {profile}</title>
<style>{STYLE}</style>
</head>
<body>
<header>
<h1>{profile} export</h1>
{controls}
<button id="copy-body" type="button">Copy body</button>
<p id="copy-status" role="status"></p>
</header>
<main id="article">{body}</main>
<script>{SCRIPT}</script>
</body>
</html>
"#
    )
}

fn field(label: &str, id: &str, value: &str, extra: &str) -> String {
    let button = if value.is_empty() {
        String::new()
    } else {
        format!(
            " <button type=\"button\" data-copy=\"{id}\" aria-label=\"Copy {label}\">Copy</button>"
        )
    };
    let unset = if value.is_empty() { "Missing" } else { value };
    format!("<div><dt>{label}</dt><dd><span id=\"{id}\">{unset}</span>{button}{extra}</dd></div>")
}

const STYLE: &str = r#"
:root{color-scheme:light dark}
body{font:16px/1.55 system-ui,sans-serif;max-width:700px;margin:0 auto;padding:16px;overflow-wrap:anywhere}
header{border:1px solid GrayText;border-radius:10px;padding:14px;margin-bottom:18px}
header h1{font-size:20px;margin:0 0 12px}
dl{margin:0} dl div{margin:10px 0} dt{font-weight:650} dd{margin:0} small{display:block;font-size:14px}
button{font:inherit;padding:.35em .65em;cursor:pointer;margin:.15em 0}
figure{margin:12px 0} figure img{display:block;height:auto;max-width:min(100%,320px);margin-bottom:6px}
#copy-status{margin:6px 0 0}
"#;

const SCRIPT: &str = r#"
const article = document.querySelector('#article')
const status = document.querySelector('#copy-status')

function legacyCopy(values) {
  const fill = event => {
    for (const [type, value] of Object.entries(values)) event.clipboardData.setData(type, value)
    event.preventDefault()
  }
  document.addEventListener('copy', fill)
  try { return document.execCommand('copy') }
  finally { document.removeEventListener('copy', fill) }
}

async function copy(values, select) {
  try {
    if (Object.keys(values).length === 1) {
      await navigator.clipboard.writeText(values['text/plain'])
    } else {
      const blobs = Object.fromEntries(Object.entries(values).map(([type, value]) => [type, new Blob([value], {type})]))
      await navigator.clipboard.write([new ClipboardItem(blobs)])
    }
    return true
  } catch {
    if (legacyCopy(values)) return true
    const range = document.createRange()
    range.selectNodeContents(select)
    getSelection().removeAllRanges()
    getSelection().addRange(range)
    return false
  }
}

document.querySelector('#copy-body').addEventListener('click', async () => {
  const copied = await copy({'text/html': article.innerHTML, 'text/plain': article.innerText}, article)
  status.textContent = copied ? 'Body copied.' : 'Body selected. Use your browser’s copy command.'
})

for (const button of document.querySelectorAll('[data-copy]')) {
  button.addEventListener('click', async () => {
    const value = document.getElementById(button.dataset.copy)
    const copied = await copy({'text/plain': value.textContent}, value)
    status.textContent = copied ? 'Copied.' : 'Text selected. Use your browser’s copy command.'
  })
}

document.querySelector('#copy-cover')?.addEventListener('click', async () => {
  try {
    const image = document.querySelector('#cover-preview')
    const canvas = document.createElement('canvas')
    canvas.width = image.naturalWidth
    canvas.height = image.naturalHeight
    canvas.getContext('2d').drawImage(image, 0, 0)
    const png = new Promise((resolve, reject) => canvas.toBlob(blob => blob ? resolve(blob) : reject()))
    await navigator.clipboard.write([new ClipboardItem({'image/png': png})])
    status.textContent = 'Cover copied as PNG.'
  } catch {
    status.textContent = 'Image copy is unavailable. Use Download cover.'
  }
})
"#;
