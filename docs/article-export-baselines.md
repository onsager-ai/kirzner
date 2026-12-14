# Historical article export baselines

The [baseline inventory](fixtures/article-export-baselines.json) freezes source,
output, and media bytes from Git objects. EN source is under `blog/` and ZH
source under `i18n/zh/docusaurus-plugin-content-blog/`, with the exact edition as
the filename stem. Output paths use the undated slug under `static/wechat/`
or `static/x/`. The ZH WeChat path omits a locale suffix. Media paths are
relative to `static/`. A null output means no committed baseline at that pin.
Media hashes attest to bytes in Git. They do not attest to independent approval
or live availability.

- **Post 4, PR #194, `69e7e0d`.** Seven ledger figures per locale replace
  explicitly marked tables. Preserve the source citations. The committed ZH
  WeChat and EN X Article outputs contain zero HTML tables. The ZH WeChat
  edition used a 16px prose floor. EN WeChat and ZH X HTML are missing.
- **One-plan, PR #222, `43d29d6`.** ZH WeChat contains four horizontally
  wrapped tables and an admonition title inside the quote. The cover preview and
  downloadable attachment refer to the same cover bytes. This revision uses
  14px prose and inline code, 13px fenced code and 11px reference superscripts.
  EN WeChat and both X Article outputs are missing.

The pinned WeChat generator, export image verifier and browser gate establish
the contract for inline styles, real WeChat article links, numbered external
references, copy controls and verified image placement. The pinned X exporter
uses article HTML, numbered upload markers and an ordered media checklist.
The legacy renderer used Prism oneDark. Kirzner's Rust renderer uses a small
inline lexer with One Dark colors, so token boundaries and unsupported languages
can differ. These are structural baselines. Byte-for-byte legacy HTML parity and
live editor behavior require separate evidence. Public regression inputs are
synthetic.
