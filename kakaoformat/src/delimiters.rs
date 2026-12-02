use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::escapes::markdown_escaped;
use crate::links::literal_url_match_end;
use crate::unicode::{is_east_asian_letter, is_punctuation};

pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
}

const URL_ESCAPED: &[u8] = b"*_~[]!&";
const BACKTICK_ENTITY: &str = "&#96;";
const STAND_INS: [char; 4] = ['\u{2e3a}', '\u{2e3b}', '\u{a673}', '\u{2e3f}'];
const CARRIAGE: char = '\u{c}';

#[derive(Clone, Copy)]
pub struct Glyphs {
    pub(crate) sentinel: char,
    pub(crate) marker: char,
    pub(crate) stand_in: char,
    pub(crate) carriage: Option<char>,
}

impl Glyphs {
    pub(crate) fn pick(input: &str) -> Option<Self> {
        let mut private = ('\u{e000}'..='\u{f8ff}').filter(|&ch| !input.contains(ch));
        let sentinel = private.next()?;
        let marker = private.next()?;
        let stand_in = STAND_INS.into_iter().find(|&ch| !input.contains(ch))?;
        let carriage = (!input.contains(CARRIAGE)).then_some(CARRIAGE);
        Some(Self {
            sentinel,
            marker,
            stand_in,
            carriage,
        })
    }

    pub(crate) fn visible(self, ch: char) -> Option<char> {
        if ch == self.marker || ch == self.stand_in {
            None
        } else if Some(ch) == self.carriage {
            Some('\r')
        } else {
            Some(ch)
        }
    }
}

pub struct Normalized {
    pub(crate) text: String,
    segments: Vec<Segment>,
    source_len: usize,
    base: Option<Box<Self>>,
}

#[derive(Clone, Copy)]
struct Segment {
    edited: usize,
    original: usize,
    len: usize,
}

impl Normalized {
    pub(crate) fn original(&self, edited: usize) -> usize {
        let position = self.staged(edited);
        self.base
            .as_ref()
            .map_or(position, |base| base.original(position))
    }

    fn staged(&self, edited: usize) -> usize {
        let index = self
            .segments
            .partition_point(|segment| segment.edited <= edited);
        let Some(segment) = index.checked_sub(1).map(|index| self.segments[index]) else {
            return self
                .segments
                .first()
                .map_or(self.source_len, |segment| segment.original);
        };
        if edited < segment.edited + segment.len {
            return segment.original + (edited - segment.edited);
        }
        self.segments
            .get(index)
            .map_or(self.source_len, |next| next.original)
    }
}

enum Edit {
    Insert(usize, String),
    Replace(Range<usize>, &'static str),
    Substitute(usize, char),
    Escape(usize),
    Marker(usize),
}

impl Edit {
    const fn key(&self) -> (usize, bool) {
        match self {
            Self::Insert(position, _) => (*position, false),
            Self::Replace(range, _) => (range.start, false),
            Self::Substitute(position, _) | Self::Escape(position) | Self::Marker(position) => {
                (*position, true)
            }
        }
    }
}

pub fn normalize(source: &str, glyphs: Glyphs) -> Normalized {
    let carriages = glyphs.carriage.map(|carriage| {
        apply(
            source,
            &lone_carriage_returns(source, carriage, glyphs.marker),
            glyphs.marker,
        )
    });
    let text = carriages
        .as_ref()
        .map_or(source, |stage| stage.text.as_str());
    let mut tasks = apply(text, &task_edits(text, glyphs.marker), glyphs.marker);
    tasks.base = carriages.map(Box::new);
    let mut normalized = normalize_stage(&tasks.text, glyphs);
    normalized.base = Some(Box::new(tasks));
    normalized
}

fn task_edits(source: &str, marker: char) -> Vec<Edit> {
    let mut edits: Vec<Edit> =
        Parser::new_ext(source, options().difference(Options::ENABLE_TABLES))
            .into_offset_iter()
            .filter_map(|(event, range)| match event {
                Event::Start(Tag::Item) => task_spacing(source, range.start, marker),
                _ => None,
            })
            .collect();
    edits.sort_by_key(Edit::key);
    edits
}

fn task_spacing(source: &str, start: usize, marker: char) -> Option<Edit> {
    let line = line_from(source, start).trim_end_matches('\r');
    let content = line.trim_start_matches([' ', '\t']);
    let width = content.find([' ', '\t'])?;
    let bytes = content.as_bytes();
    let bullet = width == 1 && matches!(bytes[0], b'-' | b'*' | b'+');
    let ordered = width > 1
        && bytes[..width - 1].iter().all(u8::is_ascii_digit)
        && matches!(bytes[width - 1], b'.' | b')');
    let body = content[width..].trim_start_matches([' ', '\t']);
    if !(bullet || ordered) || !checkbox(body) {
        return None;
    }
    let after = start + line.len() - body.len() + 3;
    let rest = &body[3..];
    if rest.trim_start_matches([' ', '\t']).is_empty() {
        return Some(Edit::Insert(start + line.len(), format!(" {marker}")));
    }
    (!rest.starts_with([' ', '\t'])).then(|| Edit::Insert(after, " ".to_owned()))
}

const fn checkbox(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0] == b'['
        && matches!(bytes[1], b' ' | b'x' | b'X')
        && bytes[2] == b']'
}

fn lone_carriage_returns(source: &str, carriage: char, marker: char) -> Vec<Edit> {
    let mut raw = Vec::new();
    let mut headings = Vec::new();
    for (event, range) in
        Parser::new_ext(source, options().difference(Options::ENABLE_TABLES)).into_offset_iter()
    {
        match event {
            Event::Start(Tag::HtmlBlock | Tag::CodeBlock(_)) => raw.push(range),
            Event::Start(Tag::Heading { .. }) => headings.push(range),
            _ => {}
        }
    }
    let mut edits = Vec::new();
    let mut begin = 0;
    for line in source.split_inclusive('\n') {
        let end = begin + line.trim_end_matches('\n').len();
        let carriage_line = CarriageLine {
            source,
            begin,
            end,
            raw: &raw,
            headings: &headings,
        };
        for (offset, _) in line.match_indices('\r') {
            edits.extend(carriage_line.edits(begin + offset, carriage, marker));
        }
        begin += line.len();
    }
    edits
}

struct CarriageLine<'a> {
    source: &'a str,
    begin: usize,
    end: usize,
    raw: &'a [Range<usize>],
    headings: &'a [Range<usize>],
}

impl CarriageLine<'_> {
    fn edits(&self, index: usize, carriage: char, marker: char) -> Vec<Edit> {
        let source = self.source;
        let prefix = &source[self.begin..index];
        let bare = bare_marker(prefix) && !self.setext_dash(prefix, index);
        if source.as_bytes().get(index + 1) == Some(&b'\n') {
            return (bare && !self.in_raw(index, true))
                .then_some(Edit::Substitute(index, marker))
                .into_iter()
                .collect();
        }
        let trailing = source.as_bytes()[index..self.end]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r'));
        if self.in_raw(index, trailing) {
            return (!trailing)
                .then_some(Edit::Substitute(index, carriage))
                .into_iter()
                .collect();
        }
        if trailing {
            return vec![if bare {
                Edit::Substitute(index, marker)
            } else {
                Edit::Replace(index..index + 1, "")
            }];
        }
        if !content_start(prefix) {
            return vec![Edit::Substitute(index, carriage)];
        }
        let spaces = source.as_bytes()[index + 1..self.end]
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        let rest = &source[index + 1 + spaces..self.end];
        let blank = index + 1..index + 1 + spaces;
        if row_interrupt(rest) || list_marker(rest) || setext_rule(rest) {
            vec![Edit::Substitute(index, marker), Edit::Replace(blank, "")]
        } else {
            vec![Edit::Replace(index..blank.end, "")]
        }
    }

    fn setext_dash(&self, prefix: &str, index: usize) -> bool {
        let after = self.headings.partition_point(|range| range.start < index);
        prefix.trim_start_matches([' ', '\t', '>']) == "-"
            && after
                .checked_sub(1)
                .is_some_and(|heading| self.headings[heading].end > index)
    }

    fn in_raw(&self, index: usize, trailing: bool) -> bool {
        let after = self.raw.partition_point(|range| range.start <= index);
        self.raw[after.saturating_sub(2)..after]
            .iter()
            .any(|range| range.contains(&index) || (range.end == self.begin && !trailing))
    }
}

fn bare_marker(line: &str) -> bool {
    let mut rest = line.trim_start_matches([' ', '\t', '>']);
    while let Some(next) = strip_list_marker(rest) {
        rest = next;
    }
    marker_width(rest) == Some(rest.len())
}

fn marker_width(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    match text.as_bytes().first()? {
        b'-' | b'*' | b'+' => Some(1),
        b'0'..=b'9' if digits <= 9 && matches!(text.as_bytes().get(digits), Some(b'.' | b')')) => {
            Some(digits + 1)
        }
        _ => None,
    }
}

fn strip_list_marker(text: &str) -> Option<&str> {
    let after = &text[marker_width(text)?..];
    after
        .starts_with([' ', '\t'])
        .then(|| after.trim_start_matches([' ', '\t']))
}

fn content_start(prefix: &str) -> bool {
    let rest = prefix.trim_start_matches([' ', '\t', '>', '\r']);
    let mut rest = match rest
        .strip_prefix("[^")
        .and_then(|label| label.find("]:").map(|end| &label[end + 2..]))
    {
        Some(content) => content,
        None => rest,
    };
    let mut listed = false;
    while let Some(next) = strip_list_marker(rest) {
        rest = next;
        listed = true;
    }
    let rest = rest.trim_start_matches([' ', '\t', '\r']);
    let rest = if listed && checkbox(rest) {
        &rest[3..]
    } else {
        rest
    };
    rest.bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
}

fn normalize_stage(source: &str, glyphs: Glyphs) -> Normalized {
    let marker = glyphs.marker;
    let analysis = Analysis::new(source);
    let mut edits = Vec::new();
    for container in &analysis.containers {
        let runs = analysis.runs(container);
        let literals = analysis.literal_urls(container, &runs);
        edits.extend(forcing_edits(source, &runs, &literals, glyphs));
        for span in &literals {
            let fence = backtick_fence_line(source, container, span.start);
            edits.extend(url_escapes(source.as_bytes(), span.clone(), fence));
        }
        let (table, delimiter) = table_edits(source, container);
        if container.paragraph {
            edits.extend(
                continuation_edits(source, container, false)
                    .into_iter()
                    .filter(|edit| !matches!(edit, Edit::Marker(position) if Some(*position) == delimiter)),
            );
        } else {
            edits.extend(lazy_underline(source, container));
        }
        edits.extend(table);
    }
    edits.extend(
        analysis
            .footnotes
            .iter()
            .filter_map(|&start| tabbed_footnote_block(source, start)),
    );
    edits.sort_by_key(Edit::key);
    apply(source, &edits, marker)
}

fn apply(source: &str, edits: &[Edit], marker: char) -> Normalized {
    let mut text = String::with_capacity(source.len() + edits.len() * 4);
    let mut segments = Vec::new();
    let mut last = 0;
    for edit in edits {
        let (position, _) = edit.key();
        copy(source, last..position, &mut text, &mut segments);
        last = position;
        match edit {
            Edit::Insert(_, value) => text.push_str(value),
            Edit::Replace(range, value) => {
                text.push_str(value);
                last = range.end;
            }
            Edit::Substitute(_, value) => {
                text.push(*value);
                last += 1;
            }
            Edit::Escape(_) => text.push('\\'),
            Edit::Marker(_) => text.push(marker),
        }
    }
    copy(source, last..source.len(), &mut text, &mut segments);
    Normalized {
        text,
        segments,
        source_len: source.len(),
        base: None,
    }
}

fn copy(source: &str, range: Range<usize>, text: &mut String, segments: &mut Vec<Segment>) {
    if range.is_empty() {
        return;
    }
    segments.push(Segment {
        edited: text.len(),
        original: range.start,
        len: range.len(),
    });
    text.push_str(&source[range]);
}

fn tabbed_footnote_block(source: &str, start: usize) -> Option<Edit> {
    let line = line_from(source, start);
    let colon = start + line.find("]:")? + 2;
    let rest = &source[colon..start + line.len()];
    let content = rest.trim_start_matches([' ', '\t']);
    let padding = rest.len() - content.len();
    if !rest[..padding].contains('\t') {
        return None;
    }
    Some(if list_marker(content) {
        Edit::Marker(colon + padding)
    } else {
        Edit::Replace(colon..colon + padding, "")
    })
}

fn lazy_underline(source: &str, container: &Container) -> Option<Edit> {
    if !container.nested {
        return None;
    }
    let body = source[container.range.clone()].trim_end_matches(['\n', '\r']);
    let begin = container.range.start + body.rfind('\n')? + 1;
    let marks = source.as_bytes()[begin..]
        .iter()
        .take_while(|&&byte| matches!(byte, b' ' | b'\t' | b'>'))
        .count();
    let prefix = container_prefix(source, *container.line_starts.first()?);
    lazy(&source[begin..begin + marks], &prefix).then_some(Edit::Marker(begin + marks))
}

fn lazy(marks: &str, prefix: &str) -> bool {
    let quotes = |text: &str| text.bytes().filter(|&byte| byte == b'>').count();
    let indent = |text: &str| {
        let tail = text.rsplit('>').next().unwrap_or_default();
        let width: usize = tail.chars().map(|ch| if ch == '\t' { 4 } else { 1 }).sum();
        if text.contains('>') {
            width.saturating_sub(1)
        } else {
            width
        }
    };
    quotes(marks) < quotes(prefix)
        || (quotes(marks) == quotes(prefix) && indent(marks) < indent(prefix).min(4))
}

fn backtick_fence_line(source: &str, container: &Container, position: usize) -> bool {
    let line = container
        .line_starts
        .partition_point(|&start| start <= position);
    let begin = line
        .checked_sub(1)
        .map_or(container.range.start, |line| container.line_starts[line]);
    source[begin..position]
        .trim_start_matches([' ', '\t', '>'])
        .starts_with("```")
}

fn url_escapes(source: &[u8], span: Range<usize>, fence: bool) -> impl Iterator<Item = Edit> {
    let trailing = span.end - 1;
    span.filter_map(move |index| {
        let byte = source[index];
        let escaped = markdown_escaped(source, index);
        if byte == b'`' {
            return (!escaped).then_some(if fence {
                Edit::Escape(index)
            } else {
                Edit::Replace(index..index + 1, BACKTICK_ENTITY)
            });
        }
        let special = URL_ESCAPED.contains(&byte) || (byte == b'\\' && index == trailing);
        (special && !escaped).then_some(Edit::Escape(index))
    })
}

struct Container {
    range: Range<usize>,
    line_starts: Vec<usize>,
    nested: bool,
    paragraph: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Inline(usize),
    Item(Option<usize>),
    Nesting,
    Other,
}

struct Analysis<'a> {
    source: &'a str,
    raw: Vec<bool>,
    containers: Vec<Container>,
    links: Vec<Range<usize>>,
    footnotes: Vec<usize>,
}

impl<'a> Analysis<'a> {
    fn new(source: &'a str) -> Self {
        let mut analysis = Self {
            source,
            raw: vec![false; source.len()],
            containers: Vec::new(),
            links: Vec::new(),
            footnotes: Vec::new(),
        };
        let mut walk = Walk::default();
        let options = options().difference(Options::ENABLE_TABLES);
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            analysis.observe(&event, range, &mut walk);
        }
        analysis
    }

    fn observe(&mut self, event: &Event<'_>, range: Range<usize>, walk: &mut Walk) {
        if matches!(event, Event::Start(Tag::FootnoteDefinition(_))) {
            self.footnotes.push(range.start);
        }
        if self.open_block(event, &range, walk) {
            return;
        }
        if block_end(event) {
            walk.contexts.pop();
            return;
        }
        let Some(container) = self.inline_container(&range, walk) else {
            return;
        };
        self.note_line_start(container, &range, walk);
        self.observe_inline(event, range, walk);
    }

    fn open_block(&mut self, event: &Event<'_>, range: &Range<usize>, walk: &mut Walk) -> bool {
        let Some(context) = block_start(event) else {
            return false;
        };
        let paragraph = matches!(event, Event::Start(Tag::Paragraph));
        if let Some(Context::Item(open)) = walk.contexts.last_mut() {
            *open = None;
        }
        let context = if context == Context::Inline(0) {
            let nested = walk
                .contexts
                .iter()
                .any(|context| matches!(context, Context::Item(_) | Context::Nesting));
            self.containers.push(Container {
                range: range.clone(),
                line_starts: Vec::new(),
                nested,
                paragraph,
            });
            walk.line_start = true;
            Context::Inline(self.containers.len() - 1)
        } else {
            context
        };
        walk.contexts.push(context);
        true
    }

    fn inline_container(&mut self, range: &Range<usize>, walk: &mut Walk) -> Option<usize> {
        match walk.contexts.last_mut()? {
            Context::Inline(index) => Some(*index),
            Context::Item(Some(index)) => {
                let container = &mut self.containers[*index];
                container.range.end = container.range.end.max(range.end);
                Some(*index)
            }
            Context::Item(open @ None) => {
                self.containers.push(Container {
                    range: range.clone(),
                    line_starts: Vec::new(),
                    nested: true,
                    paragraph: true,
                });
                walk.line_start = true;
                *open = Some(self.containers.len() - 1);
                *open
            }
            Context::Nesting | Context::Other => None,
        }
    }

    fn note_line_start(&mut self, container: usize, range: &Range<usize>, walk: &mut Walk) {
        if walk.line_start {
            let escaped = range.start > 0 && markdown_escaped(self.source.as_bytes(), range.start);
            let start = if escaped {
                range.start - 1
            } else {
                range.start
            };
            self.containers[container].line_starts.push(start);
        }
        walk.line_start = false;
    }

    fn observe_inline(&mut self, event: &Event<'_>, range: Range<usize>, walk: &mut Walk) {
        let source = self.source;
        match event {
            Event::SoftBreak | Event::HardBreak => walk.line_start = true,
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink | LinkType::Email,
                ..
            }) => walk.literal += 1,
            Event::End(TagEnd::Link) if walk.autolinks.last() == Some(&true) => walk.literal -= 1,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => self.links.push(range),
            Event::Start(Tag::Emphasis) => self.mark_delimiters(range, 1),
            Event::Start(Tag::Strong) => self.mark_delimiters(range, 2),
            Event::Start(Tag::Strikethrough) => {
                let width = source.as_bytes()[range.clone()]
                    .iter()
                    .take_while(|&&byte| byte == b'~')
                    .count();
                self.mark_delimiters(range, width.min(2));
            }
            Event::Text(text) if walk.literal == 0 && source[range.clone()] == **text => {
                self.raw[range].fill(true);
            }
            _ => {}
        }
        track_links(event, walk);
    }

    fn mark_delimiters(&mut self, range: Range<usize>, width: usize) {
        self.raw[range.start..range.start + width].fill(true);
        self.raw[range.end - width..range.end].fill(true);
    }

    fn runs(&self, container: &Container) -> Vec<Run> {
        let source = self.source;
        let bytes = source.as_bytes();
        let mut runs = Vec::new();
        let mut index = container.range.start;
        while index < container.range.end {
            let byte = bytes[index];
            if !self.raw[index]
                || !matches!(byte, b'*' | b'_' | b'~')
                || markdown_escaped(bytes, index)
            {
                index += 1;
                continue;
            }
            let end = index
                + bytes[index..container.range.end]
                    .iter()
                    .zip(&self.raw[index..])
                    .take_while(|&(&next, &raw)| next == byte && raw)
                    .count();
            runs.push(Run::new(source, container, index..end));
            index = end;
        }
        runs
    }

    fn literal_urls(&self, container: &Container, runs: &[Run]) -> Vec<Range<usize>> {
        let source = self.source;
        let mut spans = Vec::new();
        let mut openers = None;
        let mut from = container.range.start;
        while let Some(found) = source[from..container.range.end].find("http") {
            let start = from + found;
            let Some(end) = self.url_match_end(source.as_bytes(), start, container.range.end)
            else {
                from = start + 1;
                continue;
            };
            let openers = openers.get_or_insert_with(|| OpenerSet::new(source, runs, &self.links));
            let end = cut_at_closer(source, start..end, &openers.active(start));
            spans.push(start..end);
            from = end;
        }
        spans
    }

    fn url_match_end(&self, bytes: &[u8], start: usize, limit: usize) -> Option<usize> {
        let end = literal_url_match_end(&bytes[..limit], start)?;
        let scheme = if bytes[start..].starts_with(b"https://") {
            8
        } else {
            7
        };
        self.raw[start..start + scheme]
            .iter()
            .all(|&raw| raw)
            .then_some(end)
    }
}

const fn block_start(event: &Event<'_>) -> Option<Context> {
    let Event::Start(tag) = event else {
        return None;
    };
    match tag {
        Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell => Some(Context::Inline(0)),
        Tag::Item => Some(Context::Item(None)),
        Tag::BlockQuote(_) | Tag::FootnoteDefinition(_) => Some(Context::Nesting),
        Tag::List(_)
        | Tag::CodeBlock(_)
        | Tag::HtmlBlock
        | Tag::Table(_)
        | Tag::TableHead
        | Tag::TableRow => Some(Context::Other),
        _ => None,
    }
}

const fn block_end(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::End(
            TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::TableCell
                | TagEnd::Item
                | TagEnd::BlockQuote(_)
                | TagEnd::FootnoteDefinition
                | TagEnd::List(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
        )
    )
}

#[derive(Default)]
struct Walk {
    contexts: Vec<Context>,
    line_start: bool,
    literal: usize,
    autolinks: Vec<bool>,
}

fn track_links(event: &Event<'_>, walk: &mut Walk) {
    match event {
        Event::Start(Tag::Link { link_type, .. }) => {
            walk.autolinks
                .push(matches!(link_type, LinkType::Autolink | LinkType::Email));
        }
        Event::End(TagEnd::Link) => {
            walk.autolinks.pop();
        }
        _ => {}
    }
}

struct Run {
    range: Range<usize>,
    byte: u8,
    quoted: bool,
    before: char,
    after: char,
    next: char,
}

impl Run {
    fn new(source: &str, container: &Container, range: Range<usize>) -> Self {
        let line_start = range.start == container.range.start
            || container.line_starts.binary_search(&range.start).is_ok();
        let previous = source[..range.start].chars().next_back().unwrap_or('\n');
        let quoted = line_start && previous == '>' && range.start != container.range.start;
        let before = if line_start && !quoted {
            '\n'
        } else {
            previous
        };
        let mut rest = source[range.end..container.range.end].chars();
        let after = rest.next().unwrap_or(' ');
        let next = rest.next().unwrap_or(' ');
        Self {
            byte: source.as_bytes()[range.start],
            range,
            quoted,
            before,
            after,
            next,
        }
    }

    const fn len(&self) -> usize {
        self.range.end - self.range.start
    }

    fn flanking(&self) -> Flanking {
        Flanking::new(self.byte, self.before, self.after)
    }

    fn can_open(&self) -> bool {
        match self.byte {
            b'*' => self.star().open,
            b'_' => self.flanking().open,
            _ => self.tilde_delimiter() && self.flanking().open,
        }
    }

    fn can_close(&self) -> bool {
        match self.byte {
            b'*' => self.star().close,
            _ => self.flanking().close,
        }
    }

    const fn digits(&self) -> bool {
        self.before.is_ascii_digit() && self.after.is_ascii_digit()
    }

    fn star(&self) -> Flanking {
        if self.digits() {
            return Flanking::default();
        }
        let mut flanking = self.flanking();
        flanking.close |= self.forced_close();
        flanking.open |= self.forced_open();
        flanking
    }

    fn forced_close(&self) -> bool {
        !self.flanking().close
            && !self.before.is_whitespace()
            && is_punctuation(self.before)
            && is_east_asian_letter(self.after)
    }

    fn forced_open(&self) -> bool {
        !self.flanking().open
            && !self.after.is_whitespace()
            && is_punctuation(self.after)
            && is_east_asian_letter(self.before)
    }

    fn underscore_close_blocked(&self) -> bool {
        self.flanking().close
            && matches!(self.after, '.' | '(')
            && self.next.is_ascii_alphanumeric()
    }

    const fn tilde_delimiter(&self) -> bool {
        self.len() == 2 && self.before != '~'
    }
}

#[derive(Default, Clone, Copy)]
struct Flanking {
    open: bool,
    close: bool,
}

impl Flanking {
    fn new(byte: u8, before: char, after: char) -> Self {
        let left = left_flanking(before, after);
        let right = right_flanking(before, after);
        if byte != b'_' {
            return Self {
                open: left,
                close: right,
            };
        }
        Self {
            open: left && (!right || is_punctuation(before)),
            close: right && (!left || is_punctuation(after)),
        }
    }
}

fn left_flanking(before: char, after: char) -> bool {
    !after.is_whitespace()
        && (!is_punctuation(after) || before.is_whitespace() || is_punctuation(before))
}

fn right_flanking(before: char, after: char) -> bool {
    !before.is_whitespace()
        && (!is_punctuation(before) || after.is_whitespace() || is_punctuation(after))
}

fn forcing_edits(
    source: &str,
    runs: &[Run],
    literals: &[Range<usize>],
    glyphs: Glyphs,
) -> Vec<Edit> {
    let bytes = source.as_bytes();
    let delimiter = |index: Option<usize>| {
        index
            .and_then(|index| bytes.get(index))
            .is_some_and(|byte| matches!(byte, b'_' | b'~'))
    };
    let runs: Vec<&Run> = runs
        .iter()
        .filter(|run| !inside(literals, run.range.start))
        .collect();
    let unmatched = unmatched_tildes(&runs);
    let mut edits = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        if run.quoted {
            edits.push(Edit::Insert(run.range.start, glyphs.stand_in.to_string()));
        }
        if escape_run(run) || unmatched[index] {
            edits.extend(run.range.clone().map(Edit::Escape));
        } else if run.byte == b'*' && run.forced_close() {
            if delimiter(run.range.start.checked_sub(1)) {
                edits.push(Edit::Insert(
                    run.range.start,
                    format!("{}{}", glyphs.stand_in, glyphs.marker),
                ));
            } else {
                edits.push(Edit::Marker(run.range.start));
            }
        } else if run.byte == b'*' && run.forced_open() {
            if delimiter(Some(run.range.end)) {
                edits.push(Edit::Insert(
                    run.range.end,
                    format!("{}{}", glyphs.marker, glyphs.stand_in),
                ));
            } else {
                edits.push(Edit::Marker(run.range.end));
            }
        }
    }
    edits
}

fn unmatched_tildes(runs: &[&Run]) -> Vec<bool> {
    let mut openers = Vec::new();
    let mut unmatched = vec![false; runs.len()];
    for (index, run) in runs.iter().enumerate() {
        if run.byte != b'~' || !run.tilde_delimiter() {
            continue;
        }
        let flanking = run.flanking();
        if flanking.close && openers.pop().is_some() {
            continue;
        }
        if flanking.open {
            openers.push(index);
        } else {
            unmatched[index] = true;
        }
    }
    for index in openers {
        unmatched[index] = true;
    }
    unmatched
}

fn escape_run(run: &Run) -> bool {
    match run.byte {
        b'*' => run.digits(),
        b'_' => run.underscore_close_blocked(),
        _ => run.len() == 1 || (run.len() == 2 && run.before == '~'),
    }
}

fn inside(spans: &[Range<usize>], position: usize) -> bool {
    let after = spans.partition_point(|span| span.start <= position);
    after
        .checked_sub(1)
        .is_some_and(|index| spans[index].contains(&position))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Opener {
    byte: u8,
    width: usize,
    closes: bool,
}

struct OpenerSet {
    candidates: Vec<(Opener, usize)>,
    expiries: Vec<(usize, Opener)>,
    added: usize,
    expired: usize,
    counts: Vec<(Opener, usize)>,
}

impl OpenerSet {
    fn new(source: &str, runs: &[Run], links: &[Range<usize>]) -> Self {
        let mut candidates = Vec::new();
        let mut expiries = Vec::new();
        for run in runs
            .iter()
            .filter(|run| run.can_open() && !closed_tilde(source, run))
        {
            let opener = Opener {
                byte: run.byte,
                width: run.len() % 3,
                closes: run.can_close(),
            };
            candidates.push((opener, run.range.end));
            let link_end = links
                .iter()
                .filter(|link| link.contains(&run.range.start))
                .map(|link| link.end)
                .min();
            expiries.extend(link_end.map(|end| (end, opener)));
        }
        expiries.sort_by_key(|&(end, _)| end);
        Self {
            candidates,
            expiries,
            added: 0,
            expired: 0,
            counts: Vec::new(),
        }
    }

    fn active(&mut self, start: usize) -> Vec<Opener> {
        while let Some(&(opener, _)) = self
            .candidates
            .get(self.added)
            .filter(|&&(_, end)| end <= start)
        {
            self.count(opener, true);
            self.added += 1;
        }
        while let Some(&(_, opener)) = self
            .expiries
            .get(self.expired)
            .filter(|&&(end, _)| end <= start)
        {
            self.count(opener, false);
            self.expired += 1;
        }
        self.counts
            .iter()
            .filter(|&&(_, count)| count > 0)
            .map(|&(opener, _)| opener)
            .collect()
    }

    fn count(&mut self, opener: Opener, add: bool) {
        let index = self
            .counts
            .iter()
            .position(|&(known, _)| known == opener)
            .unwrap_or_else(|| {
                self.counts.push((opener, 0));
                self.counts.len() - 1
            });
        let count = &mut self.counts[index].1;
        *count = if add { *count + 1 } else { *count - 1 };
    }
}

fn closed_tilde(source: &str, run: &Run) -> bool {
    if run.byte != b'~' {
        return false;
    }
    let bytes = source.as_bytes();
    let mut scan = run.range.end;
    while let Some(offset) = bytes[scan..]
        .iter()
        .position(|&byte| matches!(byte, b'~' | b'\n'))
    {
        let index = scan + offset;
        if bytes[index] == b'\n' {
            return false;
        }
        let end = index
            + bytes[index..]
                .iter()
                .take_while(|&&byte| byte == b'~')
                .count();
        scan = end;
        if end - index > run.len() {
            return false;
        }
        match bytes[index - 1] {
            b'\\' if end - index == 1 && escapes_next(bytes, run.range.end, index) => continue,
            b' ' | b'\t' | b'\\' => return false,
            _ => {}
        }
        let before = source[..index].chars().next_back().unwrap_or(' ');
        let after = source[end..]
            .chars()
            .next()
            .filter(|&ch| ch != '\n')
            .unwrap_or(' ');
        let closer = Flanking::new(b'~', before, after);
        if !closer.close {
            return false;
        }
        let rule_of_three = (run.can_close() || closer.open)
            && (run.len() + end - index).is_multiple_of(3)
            && !(end - index).is_multiple_of(3);
        return !rule_of_three
            && end - index == run.len()
            && plain_inline(&bytes[run.range.end..index]);
    }
    false
}

fn escapes_next(bytes: &[u8], from: usize, index: usize) -> bool {
    let slashes = bytes[from..index]
        .iter()
        .rev()
        .take_while(|&&byte| byte == b'\\')
        .count();
    slashes % 2 == 1
}

fn plain_inline(inner: &[u8]) -> bool {
    let mut index = 0;
    while let Some(&byte) = inner.get(index) {
        if byte == b'\\' && index + 1 < inner.len() {
            index += 2;
            continue;
        }
        if matches!(
            byte,
            b'`' | b'!' | b'[' | b']' | b'<' | b'*' | b'_' | b'~' | b':' | b'\n'
        ) {
            return false;
        }
        index += 1;
    }
    true
}

fn cut_at_closer(source: &str, span: Range<usize>, openers: &[Opener]) -> usize {
    let tail = source[span.end..]
        .find(|ch: char| !matches!(ch, '*' | '_' | '~'))
        .map_or(source.len(), |offset| {
            let next = span.end + offset;
            next + source[next..].chars().next().map_or(0, char::len_utf8)
        });
    let line = &source[span.start..tail];
    let mut end = span.end - span.start;
    if !line.as_bytes()[..end]
        .iter()
        .any(|byte| matches!(byte, b'*' | b'_' | b'~'))
    {
        return span.end;
    }
    for &opener in openers {
        if let Some(index) = (0..end).find(|&index| closes(line, index, opener)) {
            end = index;
        }
    }
    span.start + end
}

fn closes(line: &str, index: usize, opener: Opener) -> bool {
    let bytes = line.as_bytes();
    if bytes[index] != opener.byte || markdown_escaped(bytes, index) {
        return false;
    }
    let before = line[..index].chars().next_back().unwrap_or(' ');
    let length = bytes[index..]
        .iter()
        .take_while(|&&byte| byte == opener.byte)
        .count();
    let after = line[index + length..].chars().next().unwrap_or(' ');
    let closer = Flanking::new(opener.byte, before, after);
    let blocked = (opener.closes || closer.open)
        && (opener.width + length).is_multiple_of(3)
        && !length.is_multiple_of(3);
    closer.close && !blocked
}

fn table_edits(source: &str, container: &Container) -> (Vec<Edit>, Option<usize>) {
    if container.line_starts.len() < 2 {
        return (Vec::new(), None);
    }
    let starts = &container.line_starts;
    let lines: Vec<&str> = starts
        .iter()
        .map(|&start| line_from(source, start))
        .collect();
    let Some((header, columns)) = table_delimiter(source, container, &lines) else {
        return (Vec::new(), None);
    };
    let line = lines[header];
    let (cells, pipe_end) = header_cells(line);
    if row_cells(line) > columns || cells > columns || (!container.paragraph && header > 0) {
        return (delimiter_pipe_escapes(source, &starts[header + 1..]), None);
    }
    let mut edits = if container.paragraph {
        Vec::new()
    } else {
        continuation_edits(source, container, true)
    };
    if header == 0 && container.nested && checkbox(line) {
        edits.push(Edit::Escape(starts[0]));
    }
    edits.extend(
        starts[header + 2..]
            .iter()
            .filter_map(|&start| escaped_terminator(source, start)),
    );
    edits.extend(delimiter_row(starts[header + 1], lines[header + 1]));
    let start = starts[header];
    if header > 0 && !line.starts_with('|') {
        edits.push(Edit::Insert(start, "|".to_owned()));
    }
    if cells < columns || !line.contains('|') {
        let missing = columns - cells + usize::from(!pipe_end);
        let end = start + line.trim_end_matches([' ', '\t', '\r']).len();
        edits.push(Edit::Insert(end, " |".repeat(missing)));
    }
    edits.extend(
        starts
            .iter()
            .zip(&lines)
            .skip(header + 2)
            .filter_map(|(&start, line)| body_row(start, line)),
    );
    (edits, Some(starts[header + 1]))
}

fn delimiter_row(start: usize, line: &str) -> Vec<Edit> {
    let mut edits = Vec::new();
    if !line.contains('|') || list_marker(line) {
        edits.push(Edit::Insert(start, "|".to_owned()));
    }
    let content = line.trim_end_matches('\r').len();
    let trimmed = line.trim_end_matches([' ', '\t', '\r']).len();
    if line[trimmed..content].contains('\t') {
        edits.push(Edit::Replace(start + trimmed..start + content, ""));
    }
    edits
}

fn table_delimiter(source: &str, container: &Container, lines: &[&str]) -> Option<(usize, usize)> {
    (1..lines.len()).find_map(|index| {
        let columns = if !container.nested && indented_rule(source, container.line_starts[index]) {
            (index + 1 < lines.len()).then_some(1)
        } else {
            delimiter_columns(lines[index])
        };
        columns.map(|columns| (index - 1, columns))
    })
}

fn body_row(start: usize, line: &str) -> Option<Edit> {
    if line.trim_matches([' ', '\t', '\r']) == "|" {
        Some(Edit::Insert(start, "|".to_owned()))
    } else {
        row_interrupt(line).then_some(Edit::Marker(start))
    }
}

fn continuation_edits(source: &str, container: &Container, underline: bool) -> Vec<Edit> {
    let interrupts = |begin: usize| {
        row_interrupt(line_from(source, begin)) || setext_underline(line_from(source, begin))
    };
    let prefix = if container.nested {
        container_prefix(source, container.line_starts[0])
    } else {
        String::new()
    };
    let first = container
        .line_starts
        .first()
        .copied()
        .unwrap_or(container.range.start);
    let end = container.range.end.min(source.len());
    let body_end = source[..end].trim_end_matches('\n').len().max(first);
    let last_begin = source[first..body_end]
        .rfind('\n')
        .map_or(first, |offset| first + offset + 1);
    let mut edits = Vec::new();
    for (offset, _) in source[first..end].match_indices('\n') {
        let begin = first + offset + 1;
        if begin >= end {
            break;
        }
        let marks = source.as_bytes()[begin..end]
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t' | b'>'))
            .count();
        edits.push(Edit::Insert(begin, prefix.clone()));
        edits.push(Edit::Replace(begin..begin + marks, ""));
        let last = begin >= last_begin;
        let rule = setext_rule(line_from(source, begin + marks));
        if ((marks > 0 && interrupts(begin + marks)) || rule) && !(underline && last) {
            edits.push(Edit::Marker(begin + marks));
        }
    }
    edits
}

fn escaped_terminator(source: &str, start: usize) -> Option<Edit> {
    let line = line_from(source, start).trim_end_matches([' ', '\t', '\r']);
    let pipe = line.len().checked_sub(1)?;
    (line.ends_with('|') && markdown_escaped(line.as_bytes(), pipe))
        .then(|| Edit::Replace(start + pipe - 1..start + pipe + 1, "\\\\"))
}

fn setext_rule(line: &str) -> bool {
    let line = line.trim_end_matches([' ', '\t', '\r']);
    !line.is_empty()
        && (line.bytes().all(|byte| byte == b'=') || line.bytes().all(|byte| byte == b'-'))
}

fn setext_underline(line: &str) -> bool {
    let line = line.trim_end_matches([' ', '\t', '\r']);
    !line.is_empty() && line.bytes().all(|byte| byte == b'=')
}

fn delimiter_pipe_escapes(source: &str, starts: &[usize]) -> Vec<Edit> {
    starts
        .iter()
        .filter(|&&start| delimiter_columns(line_from(source, start)).is_some())
        .filter_map(|&start| {
            let line = line_from(source, start).as_bytes();
            (0..line.len())
                .find(|&index| line[index] == b'|' && !markdown_escaped(line, index))
                .map(|index| Edit::Escape(start + index))
        })
        .collect()
}

fn row_interrupt(line: &str) -> bool {
    let bytes = line.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    let rest = |index: usize| {
        bytes
            .get(index)
            .is_none_or(|&byte| matches!(byte, b' ' | b'\t' | b'\r'))
    };
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let run = bytes.iter().take_while(|&&byte| byte == first).count();
    match first {
        b'-' | b'*' | b'+' if rest(1) => true,
        b'-' | b'*' | b'_' => horizontal_rule(line, first),
        b'>' | b'<' => true,
        b'[' => bytes.get(1) == Some(&b'^'),
        b'#' => run <= 6 && rest(run),
        b'`' | b'~' => run >= 3,
        b'0'..=b'9' => {
            digits <= 9 && matches!(bytes.get(digits), Some(b'.' | b')')) && rest(digits + 1)
        }
        _ => false,
    }
}

fn list_marker(line: &str) -> bool {
    let bytes = line.as_bytes();
    let rest = |index: usize| {
        bytes
            .get(index)
            .is_none_or(|&byte| matches!(byte, b' ' | b'\t' | b'\r'))
    };
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    match bytes.first() {
        Some(b'-' | b'*' | b'+') => rest(1),
        Some(b'0'..=b'9') => {
            digits <= 9 && matches!(bytes.get(digits), Some(b'.' | b')')) && rest(digits + 1)
        }
        _ => false,
    }
}

fn horizontal_rule(line: &str, marker: u8) -> bool {
    let line = line.trim_end_matches(['\r']);
    line.bytes()
        .all(|byte| byte == marker || byte == b' ' || byte == b'\t')
        && line.bytes().filter(|&byte| byte == marker).count() >= 3
}

fn header_cells(line: &str) -> (usize, bool) {
    let bytes = line.trim_matches([' ', '\t', '\r']).as_bytes();
    let separators: Vec<usize> = (0..bytes.len())
        .filter(|&index| bytes[index] == b'|' && (index == 0 || bytes[index - 1] != b'\\'))
        .collect();
    let leading = separators.first() == Some(&0);
    let trailing = separators
        .last()
        .is_some_and(|&index| index + 1 == bytes.len());
    let cells = separators.len() - usize::from(leading) + usize::from(!trailing);
    (cells, trailing)
}

fn row_cells(line: &str) -> usize {
    let line = line.trim_matches([' ', '\t', '\r']);
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    if line.is_empty() {
        return 0;
    }
    let bytes = line.as_bytes();
    1 + (0..bytes.len())
        .filter(|&index| bytes[index] == b'|' && (index == 0 || bytes[index - 1] != b'\\'))
        .count()
}

fn delimiter_columns(line: &str) -> Option<usize> {
    let line = line.trim_end_matches('\r');
    let allowed = line
        .bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'-' | b'|' | b':'));
    if !allowed || line.bytes().all(|byte| byte == b'-') {
        return None;
    }
    let mut columns: Vec<&str> = line.split('|').collect();
    if columns
        .first()
        .is_some_and(|column| column.trim().is_empty())
    {
        columns.remove(0);
    }
    if columns
        .last()
        .is_some_and(|column| column.trim().is_empty())
    {
        columns.pop();
    }
    let valid = !columns.is_empty()
        && columns.iter().all(|column| {
            let column = column.trim();
            let column = column.strip_prefix(':').unwrap_or(column);
            let column = column.strip_suffix(':').unwrap_or(column);
            !column.is_empty() && column.bytes().all(|byte| byte == b'-')
        });
    valid.then_some(columns.len())
}

fn indent_width(source: &str, start: usize) -> usize {
    source[line_begin(source, start)..start]
        .chars()
        .map(|ch| if ch == '\t' { 4 } else { 1 })
        .sum()
}

fn indented_rule(source: &str, start: usize) -> bool {
    let line = line_from(source, start).trim_end_matches([' ', '\t', '\r']);
    indent_width(source, start) > 3 && !line.is_empty() && line.bytes().all(|byte| byte == b'-')
}

fn line_begin(source: &str, position: usize) -> usize {
    source[..position].rfind('\n').map_or(0, |index| index + 1)
}

fn line_from(source: &str, start: usize) -> &str {
    let end = source[start..]
        .find('\n')
        .map_or(source.len(), |end| start + end);
    &source[start..end]
}

fn container_prefix(source: &str, content: usize) -> String {
    let text = &source[line_begin(source, content)..content];
    let label = text
        .find("[^")
        .filter(|&label| text[label..].contains("]:"));
    let outer = label.map_or(text, |label| &text[..label]);
    let mut prefix: String = outer
        .chars()
        .map(|ch| if ch == '>' || ch == '\t' { ch } else { ' ' })
        .collect();
    if label.is_some() {
        prefix.push_str("    ");
    }
    prefix
}
