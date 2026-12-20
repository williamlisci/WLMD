use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::str;

use ammonia::UrlRelative;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedText {
    pub content: String,
    pub line_ending: LineEnding,
    pub has_bom: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMarkdown {
    pub html: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMap {
    line_starts: Vec<usize>,
    content_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownError {
    InvalidUtf8,
}

impl std::fmt::Display for MarkdownError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUtf8 => formatter.write_str("file content is not valid UTF-8"),
        }
    }
}

impl std::error::Error for MarkdownError {}

impl LineMap {
    pub fn new(content: &str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(
            content
                .bytes()
                .enumerate()
                .filter_map(|(offset, byte)| (byte == b'\n').then_some(offset + 1)),
        );
        Self {
            line_starts,
            content_len: content.len(),
        }
    }

    pub fn line_for_offset(&self, offset: usize) -> Option<usize> {
        if offset > self.content_len {
            return None;
        }
        let index = self.line_starts.partition_point(|start| *start <= offset);
        Some(index)
    }
}

pub fn normalize_file_content(bytes: &[u8]) -> Result<NormalizedText, MarkdownError> {
    let has_bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
    let bytes = if has_bom { &bytes[3..] } else { bytes };
    let source = str::from_utf8(bytes).map_err(|_| MarkdownError::InvalidUtf8)?;
    let line_ending = detect_line_ending(source);
    let content = source.replace("\r\n", "\n").replace('\r', "\n");
    Ok(NormalizedText {
        content,
        line_ending,
        has_bom,
    })
}

fn detect_line_ending(source: &str) -> LineEnding {
    let bytes = source.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\r' {
            return if bytes.get(index + 1) == Some(&b'\n') {
                LineEnding::Crlf
            } else {
                LineEnding::Cr
            };
        }
        if *byte == b'\n' {
            return LineEnding::Lf;
        }
    }
    LineEnding::Lf
}

pub fn render_markdown(source: &str) -> Result<RenderedMarkdown, MarkdownError> {
    let normalized = normalize_file_content(source.as_bytes())?;
    let (markdown, math) = extract_math(&normalized.content);
    let line_map = LineMap::new(&markdown);
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);

    let events: Vec<_> = Parser::new_ext(&markdown, options)
        .into_offset_iter()
        .collect();
    let source_ends = source_end_lines(&events, &line_map);
    let mermaid_blocks = mermaid_block_indices(&events);
    let mut mapped_events = Vec::with_capacity(events.len());

    for (index, (event, range)) in events.into_iter().enumerate() {
        let event = match event {
            Event::Start(tag) => {
                let source_start = line_map.line_for_offset(range.start).unwrap_or(1);
                let source_end = source_ends.get(&index).copied().unwrap_or(source_start);
                match opening_html(&tag, source_start, source_end) {
                    Some(html) => Event::Html(html.into()),
                    None => Event::Start(tag),
                }
            }
            Event::End(TagEnd::CodeBlock) if mermaid_blocks.contains(&index) => {
                Event::Html("</pre>\n".into())
            }
            event => event,
        };
        mapped_events.push(event);
    }

    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, mapped_events.into_iter());
    html = sanitize_html(&html);
    restore_math(&mut html, &math);

    Ok(RenderedMarkdown { html })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MathKind {
    Inline,
    Display,
}

#[derive(Debug)]
struct MathPlaceholder {
    token: String,
    source: String,
    kind: MathKind,
    start_line: usize,
    end_line: usize,
}

fn extract_math(source: &str) -> (String, Vec<MathPlaceholder>) {
    let code = code_mask(source);
    let bytes = source.as_bytes();
    let mut output = String::with_capacity(source.len());
    let mut placeholders = Vec::new();
    let mut copied_until = 0;
    let mut index = 0;
    let mut current_line = 1;
    let mut token_prefix = "WLMDMATHPLACEHOLDER".to_owned();
    while source.contains(&token_prefix) {
        token_prefix.push('_');
    }

    while index < bytes.len() {
        if bytes[index] != b'$' || code[index] || is_escaped(bytes, index) {
            if bytes[index] == b'\n' {
                current_line += 1;
            }
            index += 1;
            continue;
        }
        let display = bytes.get(index + 1) == Some(&b'$');
        if !display && (index > 0 && bytes[index - 1] == b'$') {
            index += 1;
            continue;
        }
        let delimiter_len = if display { 2 } else { 1 };
        let Some(end) = find_math_end(bytes, &code, index + delimiter_len, display) else {
            index += delimiter_len;
            continue;
        };
        let source_end = end + delimiter_len;
        let formula = &source[index + delimiter_len..end];
        if formula.is_empty() || (!display && formula.contains('\n')) {
            current_line += source[index..source_end]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count();
            index = source_end;
            continue;
        }

        output.push_str(&source[copied_until..index]);
        let token = format!("{token_prefix}{}", placeholders.len());
        output.push_str(&token);
        let preserved_newlines = source[index..source_end]
            .bytes()
            .filter(|b| *b == b'\n')
            .count();
        output.extend(std::iter::repeat_n('\n', preserved_newlines));
        let start_line = current_line;
        let end_line = start_line + preserved_newlines;
        placeholders.push(MathPlaceholder {
            token,
            source: formula.to_owned(),
            kind: if display {
                MathKind::Display
            } else {
                MathKind::Inline
            },
            start_line,
            end_line,
        });
        current_line += preserved_newlines;
        copied_until = source_end;
        index = source_end;
    }
    output.push_str(&source[copied_until..]);
    (output, placeholders)
}

fn code_mask(source: &str) -> Vec<bool> {
    let bytes = source.as_bytes();
    let mut mask = vec![false; bytes.len()];
    let mut line_start = 0;
    let mut fence: Option<(u8, usize)> = None;

    while line_start < bytes.len() {
        let line_end = bytes[line_start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(bytes.len(), |offset| line_start + offset + 1);
        let line = &bytes[line_start..line_end];
        let fence_info = fence_marker(line);
        if let Some((marker, length)) = fence {
            mask[line_start..line_end].fill(true);
            if fence_info.is_some_and(|(candidate, count)| candidate == marker && count >= length) {
                fence = None;
            }
        } else if let Some(marker) = fence_info {
            mask[line_start..line_end].fill(true);
            fence = Some(marker);
        }
        line_start = line_end;
    }

    let mut index = 0;
    while index < bytes.len() {
        if mask[index] || bytes[index] != b'`' {
            index += 1;
            continue;
        }
        let run_end = run_end(bytes, index, b'`');
        let run_len = run_end - index;
        let closing = find_backtick_run(bytes, &mask, run_end, run_len);
        if let Some(end) = closing {
            mask[index..end].fill(true);
            index = end;
        } else {
            index = run_end;
        }
    }
    mask
}

fn fence_marker(line: &[u8]) -> Option<(u8, usize)> {
    let mut index = 0;
    while index < line.len() && line[index] == b' ' && index < 3 {
        index += 1;
    }
    let marker = *line.get(index)?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let end = run_end(line, index, marker);
    (end - index >= 3).then_some((marker, end - index))
}

fn find_backtick_run(
    bytes: &[u8],
    mask: &[bool],
    mut index: usize,
    length: usize,
) -> Option<usize> {
    while index < bytes.len() {
        if mask[index] || bytes[index] != b'`' {
            index += 1;
            continue;
        }
        let end = run_end(bytes, index, b'`');
        if end - index == length {
            return Some(end);
        }
        index = end;
    }
    None
}

fn run_end(bytes: &[u8], start: usize, byte: u8) -> usize {
    let mut end = start;
    while bytes.get(end) == Some(&byte) {
        end += 1;
    }
    end
}

fn find_math_end(bytes: &[u8], code: &[bool], mut index: usize, display: bool) -> Option<usize> {
    while index < bytes.len() {
        if bytes[index] == b'\n' && !display {
            return None;
        }
        if bytes[index] == b'$' && !code[index] && !is_escaped(bytes, index) {
            let is_double = bytes.get(index + 1) == Some(&b'$');
            if is_double == display {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

fn is_escaped(bytes: &[u8], index: usize) -> bool {
    let mut backslashes = 0;
    let mut cursor = index;
    while cursor > 0 && bytes[cursor - 1] == b'\\' {
        backslashes += 1;
        cursor -= 1;
    }
    backslashes % 2 == 1
}

fn source_end_lines(
    events: &[(Event<'_>, std::ops::Range<usize>)],
    line_map: &LineMap,
) -> HashMap<usize, usize> {
    let mut stack: Vec<(TagEnd, Option<usize>)> = Vec::new();
    let mut ends = HashMap::new();
    for (index, (event, range)) in events.iter().enumerate() {
        match event {
            Event::Start(tag) => stack.push((tag.to_end(), block_tag_name(tag).map(|_| index))),
            Event::End(end) => {
                if let Some((expected_end, Some(start_index))) = stack.pop()
                    && expected_end == *end
                {
                    let last_offset = range.end.saturating_sub(1);
                    let end_line = line_map.line_for_offset(last_offset).unwrap_or(1);
                    ends.insert(start_index, end_line);
                }
            }
            _ => {}
        }
    }
    ends
}

fn mermaid_block_indices(events: &[(Event<'_>, std::ops::Range<usize>)]) -> HashSet<usize> {
    let mut blocks = HashSet::new();
    let mut stack = Vec::new();
    for (index, (event, _)) in events.iter().enumerate() {
        match event {
            Event::Start(tag) => {
                let is_mermaid = matches!(
                    tag,
                    Tag::CodeBlock(CodeBlockKind::Fenced(language))
                        if language.trim().eq_ignore_ascii_case("mermaid")
                );
                stack.push(is_mermaid);
                if is_mermaid {
                    blocks.insert(index);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if stack.pop().unwrap_or(false) {
                    blocks.insert(index);
                }
            }
            Event::End(_) => {
                stack.pop();
            }
            _ => {}
        }
    }
    blocks
}

fn block_tag_name(tag: &Tag<'_>) -> Option<&'static str> {
    match tag {
        Tag::Paragraph => Some("p"),
        Tag::Heading { level, .. } => Some(heading_tag(*level)),
        Tag::BlockQuote(_) => Some("blockquote"),
        Tag::Item => Some("li"),
        Tag::Table(_) => Some("table"),
        Tag::FootnoteDefinition(_) => Some("div"),
        Tag::CodeBlock(_) => Some("pre"),
        _ => None,
    }
}

fn heading_tag(level: pulldown_cmark::HeadingLevel) -> &'static str {
    match level {
        pulldown_cmark::HeadingLevel::H1 => "h1",
        pulldown_cmark::HeadingLevel::H2 => "h2",
        pulldown_cmark::HeadingLevel::H3 => "h3",
        pulldown_cmark::HeadingLevel::H4 => "h4",
        pulldown_cmark::HeadingLevel::H5 => "h5",
        pulldown_cmark::HeadingLevel::H6 => "h6",
    }
}

fn opening_html(tag: &Tag<'_>, start: usize, end: usize) -> Option<String> {
    let source_attrs = format!(" data-source-line=\"{start}\" data-source-end=\"{end}\"");
    match tag {
        Tag::CodeBlock(CodeBlockKind::Fenced(language))
            if language.trim().eq_ignore_ascii_case("mermaid") =>
        {
            Some(format!("<pre class=\"mermaid\"{source_attrs}>"))
        }
        Tag::CodeBlock(CodeBlockKind::Fenced(language)) => {
            let language = language.trim();
            if language.is_empty() {
                Some(format!("<pre{source_attrs}><code>"))
            } else {
                Some(format!(
                    "<pre{source_attrs}><code class=\"language-{}\">",
                    escape_html(language)
                ))
            }
        }
        Tag::CodeBlock(CodeBlockKind::Indented) => Some(format!("<pre{source_attrs}><code>")),
        _ => block_tag_name(tag).map(|name| format!("<{name}{source_attrs}>")),
    }
}

fn sanitize_html(html: &str) -> String {
    let tags = HashSet::from([
        "p",
        "br",
        "hr",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "ul",
        "ol",
        "li",
        "input",
        "blockquote",
        "pre",
        "code",
        "span",
        "div",
        "em",
        "strong",
        "del",
        "s",
        "sup",
        "sub",
        "a",
        "img",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        "section",
        "ins",
        "mark",
    ]);
    let mut attributes = HashMap::new();
    for tag in [
        "span", "div", "pre", "code", "sup", "section", "li", "input",
    ] {
        attributes.insert(tag, HashSet::from(["class"]));
    }
    for tag in ["h1", "h2", "h3", "h4", "h5", "h6", "li", "sup", "section"] {
        attributes
            .entry(tag)
            .or_insert_with(HashSet::new)
            .insert("id");
    }
    for tag in [
        "p",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "li",
        "table",
        "blockquote",
        "pre",
        "div",
    ] {
        let attrs = attributes.entry(tag).or_insert_with(HashSet::new);
        attrs.insert("data-source-line");
        attrs.insert("data-source-end");
    }
    attributes.insert("a", HashSet::from(["href", "title"]));
    attributes.insert("img", HashSet::from(["src", "alt", "title"]));
    attributes.insert("td", HashSet::from(["align"]));
    attributes.insert("th", HashSet::from(["align"]));
    attributes.insert(
        "input",
        HashSet::from(["class", "type", "checked", "disabled"]),
    );

    let schemes = HashSet::from(["http", "https", "mailto", "mdasset", "data"]);
    ammonia::Builder::default()
        .tags(tags)
        .tag_attributes(attributes)
        .generic_attributes(HashSet::new())
        .url_schemes(schemes)
        .url_relative(UrlRelative::PassThrough)
        .attribute_filter(|tag, attribute, value| {
            if !matches!(attribute, "href" | "src") {
                return Some(Cow::Borrowed(value));
            }

            let value_trimmed = value.trim_start();
            if value_trimmed
                .get(..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
            {
                let is_image_data = tag == "img"
                    && attribute == "src"
                    && value_trimmed
                        .split_once(',')
                        .and_then(|(metadata, _)| metadata.split(';').next())
                        .is_some_and(|media_type| {
                            [
                                "data:image/png",
                                "data:image/jpeg",
                                "data:image/gif",
                                "data:image/webp",
                            ]
                            .iter()
                            .any(|allowed| media_type.eq_ignore_ascii_case(allowed))
                        });
                return is_image_data.then_some(Cow::Borrowed(value));
            }

            if value_trimmed
                .get(..7)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mdasset"))
                && !(tag == "img" && attribute == "src")
            {
                return None;
            }

            Some(Cow::Borrowed(value))
        })
        .clean(html)
        .to_string()
}

fn restore_math(html: &mut String, placeholders: &[MathPlaceholder]) {
    let Some(first_token) = placeholders.first().map(|placeholder| &placeholder.token) else {
        return;
    };
    let prefix_end = first_token
        .trim_end_matches(|character: char| character.is_ascii_digit())
        .len();
    let prefix = &first_token[..prefix_end];
    let occurrences = math_occurrences(html, prefix, placeholders.len());
    let paragraph_replacements = standalone_display_paragraphs(html, &occurrences, placeholders);
    let mut output = String::with_capacity(html.len());
    let mut cursor = 0;
    let mut occurrence_index = 0;
    let mut replacement_index = 0;

    while occurrence_index < occurrences.len() || replacement_index < paragraph_replacements.len() {
        while occurrence_index < occurrences.len() && occurrences[occurrence_index].start < cursor {
            occurrence_index += 1;
        }

        let occurrence = occurrences.get(occurrence_index);
        let replacement = paragraph_replacements.get(replacement_index);
        if let Some(replacement) = replacement
            && occurrence.is_none_or(|occurrence| replacement.start <= occurrence.start)
        {
            output.push_str(&html[cursor..replacement.start]);
            output.push_str(&replacement.html);
            cursor = replacement.end;
            replacement_index += 1;
            continue;
        }

        let Some(occurrence) = occurrence else {
            break;
        };
        let Some(placeholder) = placeholders.get(occurrence.placeholder_index) else {
            occurrence_index += 1;
            continue;
        };
        output.push_str(&html[cursor..occurrence.start]);
        let escaped = escape_html(&placeholder.source);
        if occurrence.inside_tag {
            output.push_str(&escaped);
        } else {
            match placeholder.kind {
                MathKind::Inline => {
                    output.push_str("<span class=\"math math-inline\">");
                    output.push_str(&escaped);
                    output.push_str("</span>");
                }
                MathKind::Display => {
                    output.push_str("<span class=\"math math-display\">");
                    output.push_str(&escaped);
                    output.push_str("</span>");
                }
            }
        }
        cursor = occurrence.end;
        occurrence_index += 1;
    }
    output.push_str(&html[cursor..]);
    *html = output;
}

struct MathOccurrence {
    start: usize,
    end: usize,
    placeholder_index: usize,
    inside_tag: bool,
}

fn math_occurrences(html: &str, prefix: &str, placeholder_count: usize) -> Vec<MathOccurrence> {
    let bytes = html.as_bytes();
    let prefix = prefix.as_bytes();
    let mut occurrences = Vec::new();
    let mut cursor = 0;
    let mut inside_tag = false;
    let mut quote = None;

    while cursor < bytes.len() {
        if bytes[cursor..].starts_with(prefix) {
            let digits_start = cursor + prefix.len();
            let mut end = digits_start;
            while bytes.get(end).is_some_and(|byte| byte.is_ascii_digit()) {
                end += 1;
            }
            let index = std::str::from_utf8(&bytes[digits_start..end])
                .ok()
                .and_then(|digits| digits.parse::<usize>().ok());
            if let Some(index) = index.filter(|index| *index < placeholder_count) {
                occurrences.push(MathOccurrence {
                    start: cursor,
                    end,
                    placeholder_index: index,
                    inside_tag,
                });
                cursor = end;
                continue;
            }
        }

        if inside_tag {
            if let Some(delimiter) = quote {
                if bytes[cursor] == delimiter {
                    quote = None;
                }
            } else {
                match bytes[cursor] {
                    b'\'' | b'"' => quote = Some(bytes[cursor]),
                    b'>' => inside_tag = false,
                    _ => {}
                }
            }
        } else if bytes[cursor] == b'<' {
            inside_tag = true;
        }
        cursor += 1;
    }
    occurrences
}

struct MathReplacement {
    start: usize,
    end: usize,
    html: String,
}

fn standalone_display_paragraphs(
    html: &str,
    occurrences: &[MathOccurrence],
    placeholders: &[MathPlaceholder],
) -> Vec<MathReplacement> {
    let mut replacements = Vec::new();
    let mut search_from = 0;
    let mut occurrence_index = 0;

    while let Some(relative_start) = html[search_from..].find("<p") {
        let paragraph_start = search_from + relative_start;
        let Some(opening_end) = html[paragraph_start..].find('>') else {
            break;
        };
        let content_start = paragraph_start + opening_end + 1;
        let Some(closing_offset) = html[content_start..].find("</p>") else {
            break;
        };
        let closing_start = content_start + closing_offset;
        let paragraph_end =
            closing_start + 4 + usize::from(html.as_bytes().get(closing_start + 4) == Some(&b'\n'));

        while occurrence_index < occurrences.len()
            && occurrences[occurrence_index].start < content_start
        {
            occurrence_index += 1;
        }
        if let Some(occurrence) = occurrences.get(occurrence_index)
            && occurrence.start < closing_start
            && html[content_start..occurrence.start].trim().is_empty()
            && html[occurrence.end..closing_start].trim().is_empty()
            && let Some(placeholder) = placeholders.get(occurrence.placeholder_index)
            && placeholder.kind == MathKind::Display
        {
            let escaped = escape_html(&placeholder.source);
            replacements.push(MathReplacement {
                start: paragraph_start,
                end: paragraph_end,
                html: format!(
                    "<div class=\"math math-display\" data-source-line=\"{}\" data-source-end=\"{}\">{escaped}</div>\n",
                    placeholder.start_line, placeholder.end_line
                ),
            });
        }
        search_from = paragraph_end;
    }
    replacements
}

fn escape_html(source: &str) -> String {
    let mut escaped = String::with_capacity(source.len());
    for character in source.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}
