use kirzner::publish::edition::{ArticleExport, ExportPlan, FigureTheme, ImagePin, render};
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
        assert!(html.contains(
            "<br/><code style=\"white-space:pre-wrap;overflow-wrap:anywhere;\">let message"
        ));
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
fn table_figures_keep_inline_and_reference_citations_in_both_profiles() {
    let source = r#"---
title: Synthetic table citations
---
{/* export-table-figures: ledger.png | Ledger */}
| Item | Evidence |
| --- | --- |
| Inline | [Inline proof](https://example.org/inline) |
| Reference | [Reference proof][proof] |

More prose.

[proof]: https://example.org/proof
"#;
    for profile in ["wechat_oa/1", "x_article/1"] {
        let mut plan = plan(profile, "en", true);
        plan.source_sha256 = sha(source.as_bytes());
        plan.images.cover = None;
        plan.images.body.truncate(1);
        let result = render(source.as_bytes(), &plan, |file| {
            assert_eq!(file, "ledger.png");
            Ok(PNG.to_vec())
        })
        .unwrap();
        assert_eq!(result.images.len(), 1);
        assert!(!result.body_html.contains("Evidence"));
        assert!(result.body_html.contains("Inline proof"));
        assert!(result.body_html.contains("Reference proof"));
        assert!(result.body_html.contains("https://example.org/inline"));
        assert!(result.body_html.contains("https://example.org/proof"));
    }
}

#[test]
fn ordinary_figures_consume_only_the_approved_image_and_leave_literal_code() {
    let source = r#"---
title: Synthetic ordinary figure
---
<figure className="illustration" aria-label="Example">

    <img alt="Figure &amp; caption" src="body.png" />

  <figcaption>A caption.</figcaption>
</figure>

    <figure>

        <img src="indented.png" alt="Literal indented code" />
    </figure>

```html
<figure>

    <img src="fenced.png" alt="Literal fenced code" />
</figure>
```

Use `<figure><img src="inline.png" /></figure>` in documentation.

10. A listed figure

    <figure>

        <img src="listed.png" alt="Listed image" />
    </figure>

![Markdown image](markdown.png)
"#;
    for profile in ["wechat_oa/1", "x_article/1"] {
        let mut plan = plan(profile, "en", false);
        plan.source_sha256 = sha(source.as_bytes());
        plan.images.cover = None;
        plan.images
            .body
            .extend(["listed.png", "markdown.png"].map(|reference| ImagePin {
                reference: reference.into(),
                file: reference.into(),
                sha256: sha(PNG),
            }));
        let result = render(source.as_bytes(), &plan, |file| {
            assert!(matches!(file, "body.png" | "listed.png" | "markdown.png"));
            Ok(PNG.to_vec())
        })
        .unwrap();
        assert_eq!(result.images.len(), 3);
        assert_eq!(result.images[0].alt, "Figure & caption");
        assert_eq!(result.images[1].alt, "Listed image");
        assert_eq!(result.images[2].alt, "Markdown image");
        assert!(result.body_html.contains("A caption."));
        let (_, item_tail) = result.body_html.split_once("A listed figure").unwrap();
        let (image, _) = item_tail.split_once("</li>").unwrap();
        let attribute = if profile == "wechat_oa/1" {
            "data-export-image=\"2\""
        } else {
            "data-export-marker=\"2\""
        };
        assert!(image.contains(attribute));
        for image in ["indented.png", "fenced.png", "inline.png"] {
            assert!(result.body_html.contains(&format!("src=&quot;{image}")));
        }
    }
}

#[test]
fn figures_preserve_fenced_samples_in_captions() {
    let source = r#"---
title: Synthetic figure with examples
---
<figure>

    <img src="body.png" alt="Approved image" />

  <figcaption>

```html
    <img src="literal-backtick.png" />
    </figcaption>
```

  </figcaption>
</figure>

- A listed caption

  <figure>

    <figcaption>
  ~~~html
      <figure>
        <img src="literal-tilde.png" />
      </figure>
  ~~~
    </figcaption>
  </figure>

> ~~~html
>     <img src="literal-outside.png" />
> ~~~

> <figure>
>   <figcaption>
> ```html
>     </figure>
>     <img src="literal-quoted.png" />
>     <!-- preserved sample comment -->
> ```
>   </figcaption>
>
>     <img src="after-sample.png" alt="Image after quoted code" />
> </figure>
"#;
    for profile in ["wechat_oa/1", "x_article/1"] {
        let mut plan = plan(profile, "en", false);
        plan.source_sha256 = sha(source.as_bytes());
        plan.images.cover = None;
        plan.images.body.push(ImagePin {
            reference: "after-sample.png".into(),
            file: "after-sample.png".into(),
            sha256: sha(PNG),
        });
        let result = render(source.as_bytes(), &plan, |file| {
            assert!(matches!(file, "body.png" | "after-sample.png"));
            Ok(PNG.to_vec())
        })
        .unwrap_or_else(|error| panic!("{profile}: {error}"));
        assert_eq!(result.images.len(), 2, "{profile}");
        assert_eq!(result.images[1].reference, "after-sample.png");
        for line in [
            "    <img src=\"literal-backtick.png\" />",
            "    </figcaption>",
            "      <figure>",
            "        <img src=\"literal-tilde.png\" />",
            "      </figure>",
            ">     <img src=\"literal-outside.png\" />",
            ">     </figure>",
            ">     <img src=\"literal-quoted.png\" />",
            ">     <!-- preserved sample comment -->",
        ] {
            assert!(
                result.markdown.lines().any(|actual| actual == line),
                "{profile}: {line}"
            );
        }
        for name in [
            "literal-backtick",
            "literal-tilde",
            "literal-outside",
            "literal-quoted",
        ] {
            assert!(
                result.body_html.contains(&format!("src=&quot;{name}.png")),
                "{profile}: {name}"
            );
        }
    }
}

#[test]
fn figures_keep_real_images_under_quote_and_list_prefixes() {
    let source = r#"---
title: Synthetic quoted figures
---
> <figure>
>
>     <img src="body.png" alt="Quoted image" />
>
>   <figcaption>Quoted caption with [a citation](https://example.org/proof).</figcaption>
> </figure>

10. A listed quote

    > <figure>
    >
    >     <picture>
    >         <img src="nested.png" alt="Nested image" />
    >     </picture>
    >
    >   <figcaption>Nested caption.</figcaption>
    > </figure>
"#;
    for profile in ["wechat_oa/1", "x_article/1"] {
        let mut plan = plan(profile, "en", false);
        plan.source_sha256 = sha(source.as_bytes());
        plan.images.cover = None;
        plan.images.body.push(ImagePin {
            reference: "nested.png".into(),
            file: "nested.png".into(),
            sha256: sha(PNG),
        });
        let result = render(source.as_bytes(), &plan, |file| {
            assert!(matches!(file, "body.png" | "nested.png"));
            Ok(PNG.to_vec())
        })
        .unwrap_or_else(|error| panic!("{profile}: {error}"));
        assert_eq!(result.images.len(), 2, "{profile}");
        assert_eq!(result.images[0].alt, "Quoted image");
        assert_eq!(result.images[1].alt, "Nested image");
        let html = &result.body_html;
        let (_, quoted) = html.split_once("<blockquote").unwrap();
        assert!(
            quoted
                .split_once("</blockquote>")
                .unwrap()
                .0
                .contains("Quoted caption")
        );
        let (_, listed) = html.split_once("A listed quote").unwrap();
        let list_item = listed.split_once("</li>").unwrap().0;
        assert!(list_item.contains("<blockquote") && list_item.contains("Nested caption."));
        assert!(html.contains("https://example.org/proof"));
    }
}

#[test]
fn themed_ledger_figures_use_the_selected_pin_and_leave_code_intact() {
    let figure = r#"<figure aria-label="Scorecard" className="infographic-frame">

  <div data-theme="light" className="theme-figure-light">

    <img alt="Light &amp; clear" height={30} src="light.png" width={20} />
    <FigureZoomLink src="light.png" alt="Zoom" locale="en" />
  </div>

  <div className="theme-figure-dark">

    <img src="dark.png" width={20} height={30} alt="Dark &amp; clear" />
    <FigureZoomLink src="dark.png" alt="Zoom" locale="en" />
  </div>
  <figcaption>Scorecard caption.</figcaption>
</figure>"#;
    let indented = r#"    <img src="literal.png" alt="Code" />"#;
    let source = format!(
        "---\ntitle: Synthetic ledger\n---\n\
         import FigureZoomLink from './zoom';\n\n\
         {figure}\n\n\
         {{/* export-table-figures: ledger.png | Ledger */}}\n\
         | Item | Evidence |\n| --- | --- |\n| Test | [Citation](https://example.net/proof) |\n\n\
         {indented}\n\n\
         ~~~mdx\n{figure}\n~~~\n"
    );
    let mut plan = plan("wechat_oa/1", "zh", true);
    plan.source_sha256 = sha(source.as_bytes());
    plan.images.cover = None;
    plan.images.body.rotate_right(1);
    let export = |plan: &ExportPlan| render(source.as_bytes(), plan, |_| Ok(PNG.to_vec()));
    assert!(
        export(&plan)
            .err()
            .unwrap()
            .to_string()
            .contains("require figure_theme")
    );
    for (theme, name, alt) in [
        (FigureTheme::Light, "light", "Light & clear"),
        (FigureTheme::Dark, "dark", "Dark & clear"),
    ] {
        let reference = format!("{name}.png");
        plan.figure_theme = Some(theme);
        assert!(
            export(&plan)
                .err()
                .unwrap()
                .to_string()
                .contains("Invalid approved image reference")
        );
        plan.images.body[0].reference.clone_from(&reference);
        plan.images.body[0].file.clone_from(&reference);
        let result = render(source.as_bytes(), &plan, |file| {
            assert!(file == reference || file == "ledger.png");
            Ok(PNG.to_vec())
        })
        .unwrap();
        assert_eq!(result.images.len(), 2);
        assert_eq!(result.images[0].reference, reference);
        assert_eq!(result.images[0].alt, alt);
        assert_eq!(result.images[1].reference, "ledger.png");
        assert!(result.body_html.contains("Scorecard caption."));
        assert!(!result.body_html.contains("<table"));
        assert!(result.body_html.contains("https://example.net/proof"));
        assert!(result.markdown.contains(indented));
        assert!(result.markdown.contains(&format!("~~~mdx\n{figure}\n~~~")));
        assert_eq!(result.body_html.matches("<pre ").count(), 2);
        let receipt: serde_json::Value = serde_json::from_slice(&result.manifest_json).unwrap();
        assert_eq!(receipt["figure_theme"], name);
        assert_eq!(receipt["body"][0]["reference"], reference);
    }
}

#[test]
fn one_plan_shape_keeps_code_tables_and_locale_specific_links() {
    let source = r#"---
title: Synthetic plan
image: cover.png
---
Here are [a blog post](/blog/related?q=1#part), [a localized post](/zh/blog/local),
[an absolute URL](https://example.org/blog/absolute), and [a site link](/about).

:::warning Check the plan
Review the options.
:::

| Option | Check |
| --- | --- |
| A | Ready |

~~~js
import mock from "./mock";
export const snippet = '<img src="example.png" />';
~~~

    <img src="literal.png" alt="Code" />
"#;
    let mut plan = plan("wechat_oa/1", "zh", false);
    plan.source_sha256 = sha(source.as_bytes());
    plan.images.body.clear();
    plan.original_url = Some("https://example.org/en/blog/one-plan".into());
    let wechat = render(source.as_bytes(), &plan, |_| Ok(PNG.to_vec())).unwrap();
    assert!(wechat.body_html.contains("<table "));
    assert!(wechat.body_html.contains("overflow-x:auto"));
    assert!(wechat.body_html.contains("⚠️ Check the plan</strong>"));
    assert_eq!(wechat.body_html.matches("<pre ").count(), 2);
    assert!(wechat.markdown.contains("import mock from \"./mock\";"));
    assert!(
        wechat
            .markdown
            .contains(r#"export const snippet = '<img src="example.png" />';"#)
    );
    assert!(wechat.markdown.contains(r#"    <img src="literal.png""#));
    assert_eq!(wechat.cover.unwrap().reference, "cover.png");

    for (locale, path) in [("en", "/blog/related"), ("zh", "/zh/blog/related")] {
        let mut x_plan = self::plan("x_article/1", locale, false);
        x_plan.source_sha256.clone_from(&plan.source_sha256);
        x_plan.original_url.clone_from(&plan.original_url);
        x_plan.images.body.clear();
        let x = render(source.as_bytes(), &x_plan, |_| Ok(PNG.to_vec())).unwrap();
        let html = x.body_html;
        assert!(html.contains(&format!("href=\"https://example.org{path}?q=1#part\"")));
        assert!(html.contains("href=\"https://example.org/zh/blog/local\""));
        assert!(html.contains("href=\"https://example.org/blog/absolute\""));
        assert!(html.contains("href=\"https://example.org/about\""));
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
