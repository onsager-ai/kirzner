use super::{Result, invalid, sha256};
use serde_json::{Value, json};
use url::Url;

/// Preview the exact DEV draft payload offline. The digest identifies these review
/// inputs. It grants no approval and does not represent a saved DEV draft.
pub fn preview_dev_draft(
    account_id: i64,
    version: u32,
    canonical_url: &str,
    title: &str,
    body_markdown: &str,
    tags: &[&str],
) -> Result<Value> {
    if account_id <= 0 || version == 0 {
        return Err(invalid("DEV requires a positive account ID and version"));
    }
    if !valid_canonical_url(canonical_url) {
        return Err(invalid(
            "DEV canonical URL must be the exact HTTPS marvinzhang.dev blog entry URL",
        ));
    }
    if title.trim().is_empty() || title.chars().any(char::is_control) {
        return Err(invalid("DEV requires a single-line article title"));
    }
    if body_markdown.trim().is_empty() || body_markdown.contains('\0') {
        return Err(invalid("DEV requires a nonempty Markdown body"));
    }
    // Forem's front matter takes precedence over JSON fields, including published.
    if body_markdown
        .trim_start_matches('\u{feff}')
        .trim_start()
        .lines()
        .next()
        .is_some_and(|line| line.trim_end() == "---")
    {
        return Err(invalid("DEV Markdown must start without YAML front matter"));
    }
    if tags.len() > 4
        || tags.iter().enumerate().any(|(index, tag)| {
            tag.is_empty()
                || !tag
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                || tags[..index].contains(tag)
        })
    {
        return Err(invalid(
            "DEV requires up to four distinct lowercase alphanumeric tags",
        ));
    }

    let review = json!({
        "destination": "https://dev.to/api/articles",
        "method": "POST",
        "account_id": account_id,
        "version": version,
        "payload": {
            "article": {
                "title": title,
                "body_markdown": body_markdown,
                "published": false,
                "canonical_url": canonical_url,
                "tags": tags,
                "ai_disclosure_level": "some_ai"
            }
        }
    });
    let review_sha256 = sha256(&serde_json::to_vec(&review)?);
    Ok(json!({
        "status": "offline_preview",
        "review": review,
        "review_sha256": review_sha256
    }))
}

fn valid_canonical_url(input: &str) -> bool {
    Url::parse(input).is_ok_and(|url| {
        url.as_str() == input
            && input
                .strip_prefix("https://marvinzhang.dev/blog/")
                .is_some_and(|path| !path.trim_matches('/').is_empty())
            && url.query().is_none()
            && url.fragment().is_none()
    })
}
