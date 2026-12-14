# Versioned offline article exports

Use the manual package command with an exact dated Markdown or MDX source and
an edition plan. WeChat Official Account and X Article are supported. A
proposal must already have the founder's approval. Packaging reads local files
and produces a handoff for operator review.

```sh
kirzner publish package --experiment experiment-1 --version 1 \
  --article drafts/2026-01-01-example.mdx --platform wechat_oa \
  --export-plan drafts/wechat-plan.json --out packages
```

An edition plan pins the renderer, platform profile, locale, source bytes,
and every image placement. Use `"x_article/1"` and `--platform x_article` for
an X Article. The same interface accepts EN and ZH editions.

```json
{
  "renderer": "kirzner-article-html/1",
  "profile": "wechat_oa/1",
  "edition": "2026-01-01-example",
  "locale": "zh",
  "source_sha256": "<SHA-256 of the exact Markdown file>",
  "original_url": "https://example.org/zh/blog/example",
  "table_figures": false,
  "wechat_links": {
    "/blog/related": "https://mp.weixin.qq.com/s/example-related"
  },
  "images": {
    "cover": {
      "reference": "cover.png",
      "file": "approved/cover.png",
      "sha256": "<approved cover SHA-256>"
    },
    "body": []
  }
}
```

- The dated edition equals the source filename stem. Select a single
  locale using `en` or `zh`. `source_sha256` takes the raw file bytes,
  before newline or frontmatter normalization. Obtain the expected SHA-256
  values from the reviewed source and media.
- Frontmatter requires `title`. It also reads `author` or a list of
  `authors` (literal names or objects with a `name`), `wechat_digest`,
  `summary`, `description`, `original_url`, `wechat_url`, and image
  metadata. Set `author` in the plan to use a display name from a separate
  author registry while retaining the exact source bytes. The WeChat digest counter uses Unicode characters and
  flags text over 120 characters for editing. Use an explicit digest or
  summary when the original source has no description.
- Set the original HTTPS URL in frontmatter or the plan. WeChat uses
  `wechat_url` to map that original URL to its published WeChat article.
  For links to other editions, supply the original destinations and their
  published WeChat URLs under `wechat_links`. Other web links render as
  numbered references on WeChat and as links in X Article. For X Article,
  a root-relative `/blog/...` link resolves on the original site's origin,
  with `/zh/blog/...` used for a ZH plan. Absolute and already localized
  links keep their destinations.
- The cover reference comes from `wechat_cover` for WeChat when provided,
  then `cover` or `image`. Set `images.cover` to `null` when the source
  has no cover. List every body image occurrence in order. Each
  `reference` matches the destination in the Markdown. Each `file` is
  relative to the plan folder. PNG, JPEG and WebP up to 10 MiB are supported.
  The exporter checks reference, order, image format and exact bytes.
  This works with source references that are URLs when the approved
  counterpart has already been placed in the local plan folder.
- A Docusaurus scorecard in an `infographic-frame` figure with
  `theme-figure-light` and `theme-figure-dark` image and zoom pairs needs
  `"figure_theme": "light"` or `"figure_theme": "dark"`. Pin the chosen
  image once at the figure's position in `images.body`. The export uses
  that image for every viewer, regardless of the helper's color scheme.
  Omit the option for editions without these figures.
- For a post that needs table figures, set `table_figures` to `true` in its
  plan and place `{/* export-table-figures: ledger.png | Figure caption */}`
  directly before the table. Separate multiple PNG references with
  ` ; `. Include them in the approved image order. Source citations from
  the replaced table remain in the article. Ordinary WeChat tables scroll
  horizontally. X Article converts ordinary table rows to lists.
- The exporter handles Markdown, common image markup, editorial comments
  and Docusaurus admonitions. It supports static assets only. Prepare
  screenshots or other approved raster equivalents before exporting active
  components, SVG diagrams or interactive content.
- The WeChat profile uses inline styles, 14px body and inline code, 13px
  block code, and 11px superscripts. Its Rust lexer uses One Dark colors
  for common token types. Prism token boundaries, language coverage and
  exact legacy HTML bytes can differ. See the [historical baselines](article-export-baselines.md).

The CLI writes an immutable package under
`<article-id>/exports/<package-digest>/<platform>/`. The digest binds the
proposal version, raw source hash, selected edition and locale, renderer
and profile versions, table figure setting, selected figure theme, receipts
for approved image placements, and output files. Open `article.html` locally to review and
copy the body and the available metadata. The helper embeds verified cover
and image downloads. The same media files are also in `assets/`. WeChat body images are shown
in the local preview. X Article emits numbered markers with the matching
upload files. If an editor removes an image during paste, upload its packaged
file manually.

WeChat also shows an estimated visible character count and the exact UTF-8
byte count of the generated body HTML. The character estimate counts decoded
text as Unicode code points, collapses whitespace, and excludes image alt
text and block layout. The byte count includes the body markup and embedded
images. Both exclude the helper controls, cover preview and page scripts.
Above 20,000 estimated characters, the helper asks the operator to review
formatting after pasting. The command still creates the package and the copy
control remains available. This threshold prompts a review. It does not
identify the cause of reported formatting loss on iOS or a platform limit.

The export uses the existing manual package lifecycle and WeChat draft
contract. After manual publication, use `publish record` with the
package's digest and approved proposal version. Older packages and the
existing `publish package` invocation without an export plan retain their
format. For the versioned profile, supply the original source path and plan
for each new export. The [Rust module](../src/publish/edition/mod.rs) also
exports standalone HTML using a caller-supplied image loader.

Rust and CLI tests use synthetic editions and image pins. GitHub-hosted CI
opens the generated packages from disk in offline Chromium and checks
copy payloads, downloads and responsive light and dark layouts. That coverage
does not establish clipboard behavior in native apps, editor paste fidelity,
or live platform acceptance.
