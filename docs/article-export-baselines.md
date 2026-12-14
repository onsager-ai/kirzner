# Historical article export baselines

The [baseline inventory](fixtures/article-export-baselines.json) reads both
editions from Git objects in the site repository at
`43d29d67514b92ad6d857ea6d85a4de33df7cf80`. EN source is under `blog/` and ZH
source under `i18n/zh/docusaurus-plugin-content-blog/`, with the exact edition
as the `.mdx` filename stem. `media_sha256` covers the source references,
including frontmatter covers, table figure directives and both themes.
Media paths are relative to `static/`.

The `outputs` entries record the historical HTML blobs independently at
the same commit. Output paths use the undated slug under `static/wechat/`
or `static/x/`. The ZH WeChat path omits a locale suffix. Each output
records its own media order. A null entry means the HTML is absent in Git.
The hashes establish byte identity for the pinned files. Operator approval
and live availability require separate evidence.

- **Post 4 prediction ledger.** Both source hashes changed since the earlier
  `69e7e0d` pin. Each locale now has 18 source image references, including
  a cover, both scorecard themes and seven ledger images for three marked
  tables. The historical ZH WeChat and EN X HTML hashes are unchanged and
  their media lists omit the new themed scorecard. Both historical outputs
  contain zero tables and the ZH WeChat prose floor is 16px. A Kirzner plan
  with `table_figures: true` pins 16 body images in source order, including
  exactly one scorecard theme, and the cover separately. Table citations
  carry through to the export. EN WeChat and ZH X HTML are absent in Git.
- **One-plan.** Each locale has one source image reference, the shared cover.
  Use a cover pin with an empty body image list and leave `table_figures`
  disabled. Historical ZH WeChat contains four horizontally
  wrapped tables and an admonition title inside the quote. The cover preview and
  downloadable attachment refer to the same cover bytes. This revision uses
  14px prose and inline code, 13px fenced code and 11px reference superscripts.
  EN WeChat and both X Article outputs are absent in Git.

The four pinned sources use frontmatter `image` for the cover and accept a
reviewed `author` and HTTPS `original_url` from the plan. One-plan also
contains fenced code with literal import and export statements. Source
compatibility was checked by inspecting the pinned Git objects. Executable
regressions use synthetic content.

The pinned WeChat generator, export image verifier and browser gate establish
the contract for inline styles, real WeChat article links, numbered external
references, copy controls and verified image placement. The pinned X exporter
uses article HTML, numbered upload markers and an ordered media checklist.
The legacy renderer used Prism oneDark. Kirzner's Rust renderer uses a small
inline lexer with One Dark colors, so token boundaries and unsupported languages
can differ. These are structural baselines. Byte-for-byte legacy HTML parity and
live editor behavior require separate evidence. Public regression inputs are
synthetic.
