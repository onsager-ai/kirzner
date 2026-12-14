use super::{
    ExportPlan, ExportProfile, FigureTheme, Locale, Result, escape, invalid, web_url, wechat_url,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use regex::{Captures, Regex};
use std::{collections::BTreeMap, fmt::Write as _, ops::Range, sync::LazyLock};
use url::Url;

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_HEADING_ATTRIBUTES);
const BLUE: &str = "color:#245e9d;color:light-dark(#245e9d,#91c0ff);";
const PROSE: &str = "font-size:14px;line-height:1.8;margin:0;padding:7px 0;";
const CELL: &str = "font-size:14px;line-height:1.5;padding:5px 10px;border:1px solid rgba(128,128,128,0.4);min-width:85px;";
const TABLE_WRAP: &str =
    "max-width:100%;overflow-x:auto;-webkit-overflow-scrolling:touch;margin:10px 0;";
const PRE: &str = "max-width:100%;overflow-x:auto;box-sizing:border-box;background:#1e1e1e;color:#abb2bf;padding:12px;border-radius:5px;margin:10px 0;";
const CODE: &str = "font-family:Consolas,Menlo,monospace;";
const X_CODE: &str = "white-space:pre-wrap;overflow-wrap:anywhere;";

static FIGURES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\{/\* export-table-figures: ([^\n]+?) \*/\}[ \t]*\n").unwrap()
});
static COMMENTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?(?:-->|\z)|\{/\*.*?(?:\*/\}|\z)").unwrap());
static FIGURE_DIV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<div(?:\s+(?:[^>"']|"[^"]*"|'[^']*')*)?>.*?</div\s*>"#).unwrap()
});
static STATIC_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)([ \t]*)(<(/?)(picture|figure|figcaption|div|img|source|FigureZoomLink)(?:\s+(?:[^>"']|"[^"]*"|'[^']*')*|/?)>)"#,
    )
    .unwrap()
});
static MARKUP_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[ \t]*(?:>[ \t]?|(?:[-+*]|[0-9]{1,9}[.)])[ \t]+))*[ \t]*$").unwrap()
});
static MDX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^[ \t]*(?:import|export) [^\n]*").unwrap());
static HTML_IMG_SELECTOR: LazyLock<scraper::Selector> =
    LazyLock::new(|| scraper::Selector::parse("img").unwrap());
static DETAILS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<details(?:\s+open)?>\s*<summary>\s*(?:\{"([^"\n]+)"\}|\{'([^'\n]+)'\}|([^<\n]+?))\s*</summary>(.*?)</details>"#).unwrap()
});
static BOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\.|\*\*[ \t]*([^*\n]+?)[ \t]*\*\*").unwrap());
static ADMONITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?ms)^:::(tip|info|warning|danger|note|caution)(?:[ \t]+([^\n]+?))?[ \t]*\n(.*?)^:::[ \t]*$").unwrap()
});

pub(super) fn prepare(body: &str, plan: &ExportPlan) -> Result<String> {
    let body = if plan.table_figures {
        replace_figures(body)?
    } else {
        body.to_owned()
    };
    let body = rewrite_outside(&body, &COMMENTS, &markup_code_ranges(&body), |_, _| {
        String::new()
    });
    let body = prepare_static_figures(&body, plan.figure_theme)?;
    // Keep indentation for images in other HTML wrappers, such as <picture>.
    let mut html_blocks = Parser::new_ext(&body, OPTIONS)
        .into_offset_iter()
        .filter_map(|(event, range)| matches!(event, Event::Start(Tag::HtmlBlock)).then_some(range))
        .peekable();
    let body = rewrite_outside(
        &body,
        &STATIC_TAG,
        &markup_code_ranges(&body),
        |matched, parts| {
            let tag = parts.get(2).unwrap();
            let name = &parts[4];
            if !name.eq_ignore_ascii_case("img") {
                return if name.eq_ignore_ascii_case("FigureZoomLink")
                    && !tag.as_str()[..tag.len() - 1].trim_end().ends_with('/')
                {
                    matched.into()
                } else {
                    (&parts[1]).into()
                };
            }
            if !parts[3].is_empty() {
                return matched.into();
            }
            let image_start = tag.start();
            while html_blocks
                .peek()
                .is_some_and(|block| block.end <= image_start)
            {
                html_blocks.next();
            }
            let indent = parts[1].len();
            let excess = html_blocks
                .peek()
                .filter(|block| block.contains(&image_start))
                .and_then(|block| markup_prefix(&body, block.start))
                .map_or(0, |prefix| excess_indent(&body, image_start, prefix.len()));
            let fragment = scraper::Html::parse_fragment(tag.as_str());
            fragment
                .select(&HTML_IMG_SELECTOR)
                .next()
                .and_then(|node| {
                    let image = image_markdown(node.attr("src")?, node.attr("alt").unwrap_or(""));
                    Some(format!(
                        "{}{image}",
                        &matched[..indent - excess.min(indent)]
                    ))
                })
                .unwrap_or_else(|| matched.into())
        },
    );
    let body = rewrite(&body, &MDX, |_, _| String::new());
    let body = rewrite(&body, &DETAILS, |_, parts| {
        let title = parts
            .get(1)
            .or_else(|| parts.get(2))
            .or_else(|| parts.get(3))
            .map_or("", |part| part.as_str());
        format!("\n## {}\n\n{}\n", title.trim(), parts[4].trim())
    });
    let body = if plan.locale == Locale::Zh {
        rewrite(&body, &BOLD, |matched, parts| {
            parts.get(1).map_or_else(
                || matched.into(),
                |text| {
                    let text = text.as_str().trim();
                    if text.is_empty() {
                        matched.into()
                    } else {
                        format!("**{text}**")
                    }
                },
            )
        })
    } else {
        body
    };
    Ok(rewrite(&body, &ADMONITION, |_, parts| {
        let (icon, default_title) = match &parts[1] {
            "tip" => ("💡", "Tip"),
            "info" => ("ℹ️", "Info"),
            "warning" => ("⚠️", "Warning"),
            "danger" => ("🚨", "Danger"),
            "caution" => ("⚠️", "Caution"),
            _ => ("📝", "Note"),
        };
        let title = parts
            .get(2)
            .map_or(default_title, |part| part.as_str().trim());
        let quoted = parts[3]
            .lines()
            .map(|line| format!("> {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        format!("\n> **{icon} {title}**\n>\n{quoted}\n")
    }))
}

fn prepare_static_figures(body: &str, theme: Option<FigureTheme>) -> Result<String> {
    let layout = markup_projection(body);
    let mut code = Vec::new();
    let mut literal = Vec::new();
    let mut containers = Vec::new();
    for (event, range) in Parser::new_ext(&layout, OPTIONS).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => code.push(range),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) | Event::Code(_) => {
                code.push(range.clone());
                literal.push(range);
            }
            Event::Start(Tag::BlockQuote(_) | Tag::Item) => containers.push(range),
            _ => {}
        }
    }
    // The contents of samples cannot supply figure boundaries or theme variants.
    let mut structural = body.as_bytes().to_vec();
    for range in literal {
        for byte in &mut structural[range] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }
    let structural = String::from_utf8(structural).unwrap();
    let mut tags = STATIC_TAG
        .captures_iter(&structural)
        .filter(|tag| tag[4].eq_ignore_ascii_case("figure"))
        .peekable();
    let mut output = String::new();
    let mut offset = 0;
    while let Some(tag) = tags.next() {
        let open = tag.get(2).unwrap();
        if !tag[3].is_empty() || in_range(&code, open.start()) {
            continue;
        }
        let Some(close) = tags.peek().filter(|next| !next[3].is_empty()) else {
            continue;
        };
        let close = close.get(2).unwrap();
        let context = |start| {
            containers[..containers.partition_point(|range| range.start <= start)]
                .iter()
                .rfind(|range| range.contains(&start))
        };
        let figure_context = context(open.start());
        if figure_context != context(close.start()) {
            continue;
        }
        let end = close.end();
        tags.next();

        let figure = &structural[open.start()..end];
        let alternate = alternate_theme(figure, open.len(), theme)?
            .map(|range| open.start() + range.start..open.start() + range.end);
        let indent = markup_prefix(body, open.start()).map(str::len);
        output.push_str(&body[offset..open.start()]);
        offset = open.start();
        for parts in STATIC_TAG.captures_iter(figure) {
            let tag_start = open.start() + parts.get(2).unwrap().start();
            if tag_start < offset {
                continue;
            }
            if let Some(alternate) = &alternate
                && alternate.contains(&tag_start)
            {
                output.push_str(&body[offset..alternate.start]);
                offset = alternate.end;
                continue;
            }
            // Blank lines can make HTML indentation look like indented code.
            // In the same Markdown container, only reduce padding before tags.
            if let Some(indent) = indent
                && context(tag_start) == figure_context
            {
                let excess = excess_indent(body, tag_start, indent);
                output.push_str(&body[offset..(tag_start - excess).max(offset)]);
                offset = tag_start;
            }
        }
        output.push_str(&body[offset..end]);
        offset = end;
    }
    output.push_str(&body[offset..]);
    Ok(output)
}

// Preserve the Markdown prefix and byte offsets while letting CommonMark see
// fences that a raw HTML block would otherwise absorb.
fn markup_projection(body: &str) -> String {
    STATIC_TAG
        .replace_all(body, |parts: &Captures<'_>| {
            let text: String = parts[2]
                .bytes()
                .map(|byte| match byte {
                    b'\r' | b'\n' => char::from(byte),
                    _ => 'x',
                })
                .collect();
            format!("{}{text}", &parts[1])
        })
        .into_owned()
}

fn markup_prefix(body: &str, start: usize) -> Option<&str> {
    let line = body[..start].rsplit('\n').next().unwrap();
    MARKUP_PREFIX.is_match(line).then(|| {
        // The quote marker consumes one optional space before its contents.
        line.rsplit_once('>').map_or(line, |(_, rest)| {
            rest.strip_prefix([' ', '\t']).unwrap_or(rest)
        })
    })
}

fn excess_indent(body: &str, start: usize, indent: usize) -> usize {
    markup_prefix(body, start)
        .filter(|prefix| prefix.trim_matches([' ', '\t']).is_empty())
        .map_or(0, |prefix| prefix.len().saturating_sub(indent))
}

fn alternate_theme(
    figure: &str,
    open_end: usize,
    theme: Option<FigureTheme>,
) -> Result<Option<Range<usize>>> {
    let opening = scraper::Html::parse_fragment(&figure[..open_end]);
    if !opening
        .root_element()
        .child_elements()
        .any(|element| has_class(element, "infographic-frame"))
    {
        return Ok(None);
    }

    // The scorecard has two sibling divs, each holding one static image.
    let mut light = None;
    let mut dark = None;
    for variant in FIGURE_DIV.find_iter(figure) {
        let fragment = scraper::Html::parse_fragment(variant.as_str());
        let Some(div) = fragment.root_element().child_elements().next() else {
            continue;
        };
        if div.select(&HTML_IMG_SELECTOR).count() != 1 {
            continue;
        }
        if has_class(div, "theme-figure-light") {
            light = Some(variant.range());
        }
        if has_class(div, "theme-figure-dark") {
            dark = Some(variant.range());
        }
    }
    let (Some(light), Some(dark)) = (light, dark) else {
        return Ok(None);
    };
    match theme {
        Some(FigureTheme::Light) => Ok(Some(dark)),
        Some(FigureTheme::Dark) => Ok(Some(light)),
        None => Err(invalid(
            "Themed figures require figure_theme: light or dark",
        )),
    }
}

fn has_class(element: scraper::ElementRef<'_>, name: &str) -> bool {
    ["class", "classname"]
        .into_iter()
        .filter_map(|attr| element.attr(attr))
        .any(|classes| classes.split_ascii_whitespace().any(|class| class == name))
}

fn code_ranges(body: &str) -> Vec<Range<usize>> {
    Parser::new_ext(body, OPTIONS)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)).then_some(range)
        })
        .collect()
}

fn markup_code_ranges(body: &str) -> Vec<Range<usize>> {
    code_ranges(&markup_projection(body))
}

fn in_range(ranges: &[Range<usize>], offset: usize) -> bool {
    ranges
        .get(ranges.partition_point(|range| range.end <= offset))
        .is_some_and(|range| range.contains(&offset))
}

// CommonMark identifies quoted, nested, fenced and indented code. Keep the
// source transforms out of those spans, including quotes inside a fence.
fn rewrite(
    body: &str,
    pattern: &Regex,
    replacement: impl FnMut(&str, &Captures<'_>) -> String,
) -> String {
    rewrite_outside(body, pattern, &code_ranges(body), replacement)
}

fn rewrite_outside(
    body: &str,
    pattern: &Regex,
    protected: &[Range<usize>],
    mut replacement: impl FnMut(&str, &Captures<'_>) -> String,
) -> String {
    pattern
        .replace_all(body, |parts: &Captures<'_>| {
            let whole = parts.get(0).unwrap();
            let content_start = whole.end() - whole.as_str().trim_start_matches([' ', '\t']).len();
            if in_range(protected, content_start) {
                whole.as_str().into()
            } else {
                replacement(whole.as_str(), parts)
            }
        })
        .into_owned()
}

fn image_markdown(reference: &str, alt: &str) -> String {
    let alt = escape(alt).replace('[', "&#91;").replace(']', "&#93;");
    let reference = escape(reference).replace('\\', "&#92;");
    format!("![{alt}](<{reference}>)")
}

fn replace_figures(body: &str) -> Result<String> {
    let protected = markup_code_ranges(body);
    let directives: Vec<_> = FIGURES
        .captures_iter(body)
        .filter(|directive| {
            let start = directive.get(0).unwrap().start();
            !protected.iter().any(|range| range.contains(&start))
        })
        .collect();
    if directives.is_empty() {
        return Ok(body.to_owned());
    }

    // Blank the directives without shifting offsets so the full parse sees
    // both complete tables and reference definitions elsewhere in the edition.
    let mut markdown = body.to_owned();
    for directive in &directives {
        let whole = directive.get(0).unwrap();
        let range = whole.start()..whole.end() - 1;
        markdown.replace_range(range.clone(), &" ".repeat(range.len()));
    }
    let mut events = Parser::new_ext(&markdown, OPTIONS).into_offset_iter();
    let mut output = String::new();
    let mut offset = 0;
    for directive in directives {
        let whole = directive.get(0).unwrap();
        let (_, table) = events
            .find(|(event, range)| {
                range.start >= whole.end() && matches!(event, Event::Start(Tag::Table(_)))
            })
            .filter(|(_, range)| range.start == whole.end())
            .ok_or_else(|| {
                invalid("An export-table-figures directive must directly precede its table")
            })?;
        output.push_str(&body[offset..whole.start()]);
        for entry in directive[1].split(" ; ") {
            let (reference, alt) = entry
                .split_once(" | ")
                .filter(|(reference, alt)| reference.ends_with(".png") && !alt.trim().is_empty())
                .ok_or_else(|| {
                    invalid("Each export table figure needs a PNG reference and alt text")
                })?;
            writeln!(output, "{}\n", image_markdown(reference, alt)).unwrap();
        }
        // Keep table citations in standalone paragraphs so subsequent
        // indented code keeps its meaning under CommonMark.
        let mut table_events = events
            .by_ref()
            .map(|(event, _)| event)
            .take_while(|event| !matches!(event, Event::End(TagEnd::Table)));
        while let Some(event) = table_events.next() {
            if let Event::Start(Tag::Link { dest_url, .. }) = event {
                let mut label = String::new();
                for part in table_events
                    .by_ref()
                    .take_while(|event| !matches!(event, Event::End(TagEnd::Link)))
                {
                    label.push_str(text_event(&part).unwrap_or_default());
                }
                let label = escape(&label).replace('[', "&#91;").replace(']', "&#93;");
                writeln!(output, "[{label}](<{}>)\n", escape(&dest_url)).unwrap();
            }
        }
        output.push('\n');
        offset = table.end;
    }
    output.push_str(&body[offset..]);
    Ok(output)
}

fn text_event<'a>(event: &'a Event<'_>) -> Option<&'a str> {
    match event {
        Event::Text(text) | Event::Code(text) => Some(text),
        Event::SoftBreak | Event::HardBreak => Some(" "),
        _ => None,
    }
}

pub(super) fn render(
    markdown: &str,
    plan: &ExportPlan,
    original: Option<&Url>,
    links: &BTreeMap<String, String>,
    image: &mut impl FnMut(&str, &str) -> Result<String>,
) -> Result<String> {
    let events = Parser::new_ext(markdown, OPTIONS).collect::<Vec<_>>();
    let mut renderer = Renderer {
        plan,
        original,
        links,
        references: Vec::new(),
        image,
    };
    let body = renderer.fragment(&events, Context::default())?;
    Ok(renderer.finish(body))
}

struct Renderer<'a, F> {
    plan: &'a ExportPlan,
    original: Option<&'a Url>,
    links: &'a BTreeMap<String, String>,
    references: Vec<(String, String)>,
    image: &'a mut F,
}

#[derive(Clone, Copy, Default)]
struct Context {
    quote: bool,
    list: bool,
    depth: u8,
}

fn take_tag<'s, 'm>(events: &mut &'s [Event<'m>]) -> Result<&'s [Event<'m>]> {
    let mut depth = 0;
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => {
                let content = &events[..index];
                *events = &events[index + 1..];
                return Ok(content);
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    Err(invalid("Unexpected unclosed Markdown element"))
}

fn wrap(tag: &str, style: &str, content: &str) -> String {
    if style.is_empty() {
        format!("<{tag}>{content}</{tag}>")
    } else {
        format!("<{tag} style=\"{style}\">{content}</{tag}>")
    }
}

impl<F: FnMut(&str, &str) -> Result<String>> Renderer<'_, F> {
    fn wechat(&self) -> bool {
        self.plan.profile == ExportProfile::WechatOa
    }

    fn fragment(&mut self, mut events: &[Event<'_>], context: Context) -> Result<String> {
        if context.depth >= 128 {
            return Err(invalid("Edition exceeds the Markdown nesting limit"));
        }
        let mut html = String::new();
        while let Some((event, tail)) = events.split_first() {
            events = tail;
            match event {
                Event::Start(tag) => {
                    let content = take_tag(&mut events)?;
                    html.push_str(&self.tag(
                        tag,
                        content,
                        Context {
                            depth: context.depth + 1,
                            ..context
                        },
                    )?);
                    if context.list
                        && !context.quote
                        && matches!(tag, Tag::Paragraph)
                        && matches!(events.first(), Some(Event::Start(Tag::Paragraph)))
                    {
                        html.push_str("<br/><br/>");
                    }
                }
                Event::Text(text) => html.push_str(&escape(text)),
                Event::Html(text) | Event::InlineHtml(text) => {
                    html.push_str(&escape(text).replace('\n', " "));
                }
                Event::Code(text) => {
                    let style = if self.wechat() {
                        format!(
                            "{CODE}{BLUE}font-size:14px;background:rgba(128,128,128,0.12);padding:1px 3px;"
                        )
                    } else {
                        X_CODE.to_owned()
                    };
                    html.push_str(&wrap("code", &style, &escape(text)));
                }
                Event::HardBreak => html.push_str("<br/>"),
                Event::SoftBreak => html.push(' '),
                Event::Rule => html.push_str("<hr/>"),
                _ => {}
            }
        }
        Ok(html)
    }

    fn tag(&mut self, tag: &Tag<'_>, events: &[Event<'_>], context: Context) -> Result<String> {
        let wx = self.wechat();
        let html = match tag {
            Tag::CodeBlock(kind) => {
                let code: String = events.iter().filter_map(text_event).collect();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or(""),
                    CodeBlockKind::Indented => "",
                };
                if wx {
                    let code = highlight(code.strip_suffix('\n').unwrap_or(&code), lang);
                    format!(
                        "<pre style=\"{PRE}\"><code style=\"{CODE}font-size:13px;line-height:1.6;white-space:nowrap;\">{code}</code></pre>"
                    )
                } else {
                    let code =
                        escape(code.strip_suffix('\n').unwrap_or(&code)).replace('\n', "<br/>");
                    if context.list {
                        format!("<br/>{}<br/>", wrap("code", X_CODE, &code))
                    } else {
                        wrap("blockquote", X_CODE, &code)
                    }
                }
            }
            Tag::Image { dest_url, .. } => {
                let alt: String = events
                    .iter()
                    .filter_map(|event| match event {
                        Event::Html(html) | Event::InlineHtml(html) => Some(html.as_ref()),
                        _ => text_event(event),
                    })
                    .collect();
                (self.image)(dest_url, &alt)?
            }
            Tag::Link { dest_url, .. } => {
                let label: String = events.iter().filter_map(text_event).collect();
                let text = self.fragment(events, context)?;
                self.link(dest_url, &label, &text)
            }
            Tag::Table(alignments) => self.table(events, alignments, context)?,
            Tag::Item => self.item(events, context)?,
            Tag::HtmlBlock => self.fragment(events, context)?,
            Tag::BlockQuote(_) => {
                let content = self.fragment(
                    events,
                    Context {
                        quote: true,
                        ..context
                    },
                )?;
                wrap(
                    "blockquote",
                    if wx {
                        "padding:8px 12px 8px 16px;margin:12px 0;border-left:3px solid rgba(64,115,190,0.65);background:rgba(64,115,190,0.10);"
                    } else {
                        ""
                    },
                    &content,
                )
            }
            Tag::List(start) => {
                let content = self.fragment(
                    events,
                    Context {
                        list: true,
                        ..context
                    },
                )?;
                match start {
                    Some(start) if wx => format!(
                        "<ol start=\"{start}\" style=\"padding-left:1.9em;margin:8px 0;list-style:decimal outside;\">{content}</ol>"
                    ),
                    Some(start) => format!("<ol start=\"{start}\">{content}</ol>"),
                    None => wrap(
                        "ul",
                        if wx {
                            "padding-left:1.4em;margin:8px 0;list-style:disc outside;"
                        } else {
                            ""
                        },
                        &content,
                    ),
                }
            }
            _ => {
                let content = self.fragment(events, context)?;
                match tag {
                    Tag::Paragraph if context.list && !context.quote => content,
                    Tag::Paragraph if wx => wrap("p", PROSE, &content),
                    Tag::Paragraph => wrap("p", "", &content),
                    Tag::Heading { level, .. } if wx => {
                        let size = [24, 20, 18, 16, 15, 14][*level as usize - 1];
                        wrap(
                            &level.to_string(),
                            &format!("font-size:{size}px;line-height:1.5;margin:18px 0 8px;"),
                            &content,
                        )
                    }
                    Tag::Heading {
                        level: HeadingLevel::H1 | HeadingLevel::H2,
                        ..
                    } => wrap("h2", "", &content),
                    Tag::Heading { .. } => wrap("h3", "", &content),
                    Tag::Strong => wrap("strong", if wx { BLUE } else { "" }, &content),
                    Tag::Emphasis => wrap("em", "", &content),
                    Tag::Strikethrough => wrap("s", "", &content),
                    _ => content,
                }
            }
        };
        Ok(html)
    }

    fn item(&mut self, mut events: &[Event<'_>], context: Context) -> Result<String> {
        let wx = self.wechat();
        let context = Context {
            list: true,
            quote: false,
            ..context
        };
        let mut html = String::new();
        let mut cursor = events;
        let mut contains_code = false;
        while let Some((event, tail)) = cursor.split_first() {
            cursor = tail;
            if matches!(event, Event::Start(Tag::CodeBlock(_))) {
                contains_code = true;
                break;
            }
            if matches!(event, Event::Start(_)) {
                take_tag(&mut cursor)?;
            }
        }
        if wx && contains_code {
            let mut run = events;
            while let Some((event, tail)) = events.split_first() {
                let start = events;
                events = tail;
                if let Event::Start(tag) = event {
                    let content = take_tag(&mut events)?;
                    if matches!(
                        tag,
                        Tag::CodeBlock(_) | Tag::List(_) | Tag::BlockQuote(_) | Tag::Table(_)
                    ) {
                        let preceding = self.fragment(&run[..run.len() - start.len()], context)?;
                        if !preceding.trim().is_empty() {
                            html.push_str(&wrap("section", "margin:0;", &preceding));
                        }
                        html.push_str(&self.tag(tag, content, context)?);
                        run = events;
                    }
                }
            }
            let trailing = self.fragment(run, context)?;
            if !trailing.trim().is_empty() {
                html.push_str(&wrap("section", "margin:0;", &trailing));
            }
        } else {
            html = self.fragment(events, context)?;
        }
        Ok(wrap(
            "li",
            if wx {
                "font-size:14px;line-height:1.8;margin:0 0 4px;"
            } else {
                ""
            },
            &html,
        ))
    }

    fn table(
        &mut self,
        mut events: &[Event<'_>],
        alignments: &[Alignment],
        context: Context,
    ) -> Result<String> {
        let mut rows = Vec::new();
        while let Some((Event::Start(_), tail)) = events.split_first() {
            events = tail;
            let mut row = take_tag(&mut events)?;
            let mut cells = Vec::new();
            while let Some((Event::Start(Tag::TableCell), tail)) = row.split_first() {
                row = tail;
                let cell = take_tag(&mut row)?;
                cells.push(self.fragment(cell, context)?);
            }
            rows.push(cells);
        }
        let Some((head, rows)) = rows.split_first() else {
            return Ok(String::new());
        };
        if !self.wechat() {
            let mut html = String::from("<ul>");
            for row in rows {
                let entries = head
                    .iter()
                    .zip(row)
                    .map(|(name, value)| format!("{name}: {value}"))
                    .collect::<Vec<_>>();
                html.push_str(&wrap("li", "", &entries.join("; ")));
            }
            html.push_str("</ul>");
            return Ok(html);
        }
        let row = |cells: &[String], header: bool| {
            let mut html = String::from("<tr>");
            for (index, cell) in cells.iter().enumerate() {
                let align = match alignments.get(index) {
                    Some(Alignment::Right) => "right",
                    Some(Alignment::Center) => "center",
                    _ => "left",
                };
                let background = if header {
                    "background:rgba(128,128,128,0.12);"
                } else {
                    ""
                };
                html.push_str(&wrap(
                    if header { "th" } else { "td" },
                    &format!("{CELL}text-align:{align};{background}"),
                    cell,
                ));
            }
            html.push_str("</tr>");
            html
        };
        let header = row(head, true);
        let body: String = rows.iter().map(|cells| row(cells, false)).collect();
        Ok(format!(
            "<section style=\"{TABLE_WRAP}\"><table style=\"width:100%;min-width:max-content;border-collapse:collapse;\"><thead>{header}</thead><tbody>{body}</tbody></table></section>"
        ))
    }

    fn link(&mut self, destination: &str, label: &str, text: &str) -> String {
        if destination.starts_with('#') || destination.is_empty() {
            return text.into();
        }
        let url = web_url(destination).or_else(|| {
            let original = self.original?;
            if destination.contains('\\') || destination.chars().any(char::is_control) {
                return None;
            }
            let path = destination
                .strip_prefix("pathname://")
                .unwrap_or(destination);
            let resolved = if self.plan.profile == ExportProfile::XArticle
                && self.plan.locale == Locale::Zh
                && destination.starts_with("/blog/")
            {
                original.join(&format!("/zh{path}"))
            } else {
                original.join(path)
            }
            .ok()?;
            web_url(resolved.as_str())
        });
        if self.wechat() {
            let mapped = self
                .links
                .get(destination)
                .or_else(|| self.links.get(url.as_ref()?.as_str()))
                .map(String::as_str)
                .or_else(|| wechat_url(destination).then_some(destination));
            if let Some(target) = mapped {
                return format!("<a href=\"{}\" style=\"{BLUE}\">{text}</a>", escape(target));
            }
            if let Some(url) = url {
                let url = url.to_string();
                let index = self
                    .references
                    .iter()
                    .position(|(seen, _)| *seen == url)
                    .unwrap_or_else(|| {
                        self.references.push((url, label.into()));
                        self.references.len() - 1
                    });
                return format!(
                    "<span style=\"{BLUE}\">{text}</span><sup style=\"{BLUE}font-size:11px;\">[{}]</sup>",
                    index + 1
                );
            }
        } else if let Some(url) = url {
            return format!("<a href=\"{}\">{text}</a>", escape(url.as_str()));
        }
        text.into()
    }

    fn finish(self, mut body: String) -> String {
        if self.wechat() {
            if !self.references.is_empty() {
                let heading = match self.plan.locale {
                    Locale::En => "References",
                    Locale::Zh => "参考资料",
                };
                write!(
                    body,
                    "<h2 style=\"font-size:20px;line-height:1.5;\">{heading}</h2>"
                )
                .unwrap();
                for (index, (url, label)) in self.references.iter().enumerate() {
                    write!(
                        body,
                        "<p style=\"{PROSE}\">[{}] {}<br/>{}</p>",
                        index + 1,
                        escape(label),
                        escape(url)
                    )
                    .unwrap();
                }
            }
            wrap(
                "section",
                "font-family:system-ui,sans-serif;font-size:14px;line-height:1.8;overflow-wrap:anywhere;color:CanvasText;",
                &body,
            )
        } else {
            if let Some(original) = self.original {
                let url = escape(original.as_str());
                let host = escape(original.host_str().unwrap_or_default());
                let original = match self.plan.locale {
                    Locale::En => format!("Originally published on <a href=\"{url}\">{host}</a>."),
                    Locale::Zh => format!("本文首发于 <a href=\"{url}\">{host}</a>。"),
                };
                body.push_str(&wrap("p", "", &original));
            }
            body
        }
    }
}

static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)(?P<comment>//[^\n]*|/\*[^*]*\*/)|(?P<string>"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')|(?P<keyword>\b(?:as|async|await|break|class|const|continue|def|else|enum|export|false|fn|for|from|function|if|impl|import|in|let|match|mod|mut|null|pub|return|self|static|struct|trait|true|type|use|var|while)\b)|(?P<number>\b\d+(?:\.\d+)?\b)"#).unwrap()
});

fn highlight(code: &str, language: &str) -> String {
    fn whitespace(text: &str) -> String {
        escape(text)
            .replace('\n', "<br/>")
            .replace(' ', "&nbsp;")
            .replace('\t', "&nbsp;&nbsp;&nbsp;&nbsp;")
    }
    if !matches!(
        language.to_ascii_lowercase().as_str(),
        "rust"
            | "rs"
            | "javascript"
            | "js"
            | "typescript"
            | "ts"
            | "json"
            | "jsx"
            | "tsx"
            | "c"
            | "cpp"
            | "go"
            | "python"
            | "py"
            | "java"
    ) {
        return whitespace(code);
    }
    let mut html = String::new();
    let mut offset = 0;
    for token in TOKENS.captures_iter(code) {
        let whole = token.get(0).unwrap();
        html.push_str(&whitespace(&code[offset..whole.start()]));
        let color = if token.name("comment").is_some() {
            "#9aa3b0"
        } else if token.name("string").is_some() {
            "#98c379"
        } else if token.name("keyword").is_some() {
            "#c678dd"
        } else {
            "#d19a66"
        };
        write!(
            html,
            "<span style=\"color:{color};\">{}</span>",
            whitespace(whole.as_str())
        )
        .unwrap();
        offset = whole.end();
    }
    html.push_str(&whitespace(&code[offset..]));
    html
}
