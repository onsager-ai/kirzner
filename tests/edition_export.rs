use kirzner::publish::edition::{ArticleExport, ExportPlan, render};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::cell::Cell;

const SOURCE: &str = include_str!("fixtures/article-export/2026-01-01-synthetic-export.mdx");
const PNG: &[u8] = include_bytes!("fixtures/article-export/synthetic-pixel.png");

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn plan(profile: &str, locale: &str, figures: bool) -> ExportPlan {
    let pin = |reference: &str| {
        json!({
            "reference": reference,
            "file": reference,
            "sha256": sha(PNG),
        })
    };
    let body = if figures {
        vec![pin("ledger.png"), pin("body.png")]
    } else {
        vec![pin("body.png")]
    };
    serde_json::from_value(json!({
        "renderer": "kirzner-article-html/1",
        "profile": profile,
        "edition": "2026-01-01-synthetic-export",
        "locale": locale,
        "source_sha256": sha(SOURCE.as_bytes()),
        "table_figures": figures,
        "wechat_links": { "/blog/another": "https://mp.weixin.qq.com/s/another" },
        "images": {"cover": pin("cover.png"), "body": body},
    }))
    .unwrap()
}

fn export(plan: &ExportPlan) -> ArticleExport {
    render(SOURCE.as_bytes(), plan, |_| Ok(PNG.to_vec())).unwrap()
}

#[test]
fn wechat_renders_inline_styles_and_preserves_quote_code_links_and_table_citations() {
    let plan = plan("wechat_oa/1", "zh", true);
    let result = export(&plan);
    let html = &result.body_html;
    assert!(!html.contains("class="));
    assert!(!html.contains("Editorial"));
    assert!(!html.contains("import Mock"));
    assert!(html.contains("正文<strong"));
    assert!(html.contains(">强调</strong>。"));
    assert!(html.contains("<blockquote") && html.contains("⚠️ Quoted warning</strong>"));
    assert!(html.contains("<ol start=\"3\" style=\"padding-left:1.9em"));
    assert!(html.contains("<section style=\"margin:0;\">A hanging numbered item"));
    assert!(
        html.contains("<pre style=")
            && html.contains("font-size:13px;line-height:1.6;white-space:nowrap;")
    );
    assert!(html.contains("<span style=\"color:#c678dd;\">let</span>"));
    assert!(html.contains("<br/>&nbsp;&nbsp;&nbsp;&nbsp;"));
    assert!(html.contains("{/*&nbsp;kept&nbsp;in&nbsp;code&nbsp;*/}"));
    assert_eq!(html.matches("<table ").count(), 1);
    assert!(html.contains("overflow-x:auto") && html.contains("background:rgba(128,128,128,0.12)"));
    assert!(html.contains("alt=\"A &quot;quote&quot; &amp; a &lt;sign&gt;\""));
    assert!(html.contains("alt=\"Ledger &quot;quotes&quot; and &amp; symbols\""));
    assert!(html.contains("https://example.net/citation"));
    assert!(html.contains("https://mp.weixin.qq.com/s/another"));
    assert!(html.contains("https://mp.weixin.qq.com/s/synthetic"));
    assert_eq!(html.matches("<a ").count(), 2);
    assert_eq!(html.matches("font-size:11px;\">[2]</sup>").count(), 2);
    assert_eq!(
        html.matches("https://example.net/source?q=a&amp;b=c")
            .count(),
        1
    );
    assert!(!html.contains("<script>"));
    assert!(!html.contains("javascript:"));
    assert!(result.copy_helper_html.contains("7/120 characters"));
    assert_eq!(result.cover.unwrap().asset.order, 1);
    assert_eq!(result.images[1].asset.order, 3);
}

#[test]
fn x_articles_use_localized_footers_upload_markers_and_paste_friendly_blocks() {
    for (locale, expected) in [("en", "Originally published on"), ("zh", "本文首发于")] {
        let result = export(&plan("x_article/1", locale, false));
        let html = &result.body_html;
        assert!(html.contains("<h2>An offline article</h2>"));
        assert!(html.contains("First heading: wrap one"));
        assert!(html.contains("data-export-marker=\"1\">[IMAGE 1]"));
        assert!(html.contains("<br/><code>let message"));
        assert!(html.contains(expected));
        assert!(!html.contains("<pre"));
        assert!(!html.contains("<table"));
        assert!(!html.contains("<img"));
        assert!(!html.contains("ledger.png"));
        assert!(!html.contains(">\n<"));
        assert!(html.contains("href=\"https://example.net/citation\""));
    }
}

#[test]
fn approval_binds_exact_source_image_slots_and_raster_bytes() {
    let mut plan = plan("wechat_oa/1", "zh", true);
    let calls = Cell::new(0);
    let bad_source = render(b"other edition", &plan, |_| {
        calls.set(calls.get() + 1);
        Ok(PNG.to_vec())
    });
    assert!(bad_source.is_err());
    assert_eq!(calls.get(), 0);
    assert!(render(SOURCE.as_bytes(), &plan, |_| Ok(b"changed image".to_vec())).is_err());
    plan.images.body.swap(0, 1);
    assert!(render(SOURCE.as_bytes(), &plan, |_| Ok(PNG.to_vec())).is_err());
    plan.images.body.swap(0, 1);
    plan.images.body.pop();
    assert!(render(SOURCE.as_bytes(), &plan, |_| Ok(PNG.to_vec())).is_err());
    plan.table_figures = false;
    plan.images.body.clear();
    assert!(render(SOURCE.as_bytes(), &plan, |_| Ok(PNG.to_vec())).is_err());
    plan.images.cover.as_mut().unwrap().sha256 = sha(b"<svg/>");
    assert!(render(SOURCE.as_bytes(), &plan, |_| Ok(b"<svg/>".to_vec())).is_err());
    plan.renderer = "unsupported".into();
    assert!(
        render(SOURCE.as_bytes(), &plan, |_| panic!(
            "unsupported versions cannot load assets"
        ))
        .is_err()
    );
}

#[test]
fn wechat_measures_only_the_generated_body_and_warns_above_20000_characters() {
    use kirzner::publish::edition::WechatBodySize;

    let budget = WechatBodySize::WARNING_ABOVE;
    let mut plan = plan("wechat_oa/1", "zh", false);
    plan.images.cover = None;
    plan.images.body.clear();
    for count in [budget - 1, budget, budget + 1, 24_149] {
        let source = format!(
            "---\ntitle: Not part of the body\n---\n{}\n",
            "字".repeat(count)
        );
        plan.source_sha256 = sha(source.as_bytes());
        let export = render(source.as_bytes(), &plan, |_| panic!("no images")).unwrap();
        let size = export.wechat_body_size.unwrap();
        assert_eq!(size.estimated_visible_characters, count);
        assert_eq!(size.html_bytes, export.body_html.len());
        assert_eq!(size.show_warning(), count > budget);
        assert_eq!(
            export
                .copy_helper_html
                .contains("id=\"wechat-size-warning\""),
            count > budget
        );
        assert!(export.copy_helper_html.contains("id=\"copy-body\""));
        let receipt: serde_json::Value = serde_json::from_slice(&export.manifest_json).unwrap();
        assert_eq!(
            receipt["wechat_body_size"]["html_bytes"],
            export.body_html.len()
        );
    }

    let source = "---\ntitle: Metadata\n---\n A   &amp; 字 ![Excluded alt](body.png)\n";
    plan.source_sha256 = sha(source.as_bytes());
    let mut pin_plan = self::plan("wechat_oa/1", "zh", false);
    plan.images.body.append(&mut pin_plan.images.body);
    let export = render(source.as_bytes(), &plan, |_| Ok(PNG.to_vec())).unwrap();
    let size = export.wechat_body_size.unwrap();
    assert_eq!(size.estimated_visible_characters, "A & 字".chars().count());
    assert!(size.html_bytes > PNG.len());
    assert!(export.body_html.contains("data:image/png;base64,"));

    plan.profile = kirzner::publish::edition::ExportProfile::XArticle;
    let export = render(source.as_bytes(), &plan, |_| Ok(PNG.to_vec())).unwrap();
    assert!(export.wechat_body_size.is_none());
    assert!(!export.copy_helper_html.contains("wechat-body-size"));
    let receipt: serde_json::Value = serde_json::from_slice(&export.manifest_json).unwrap();
    assert!(receipt.get("wechat_body_size").is_none());
}
