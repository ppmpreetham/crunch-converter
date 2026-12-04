use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::config::{BODY_POINTS, CODE_POINTS, DEFAULT_TITLE, HEADING_POINTS};

pub const MARKDOWN_OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8),
    Paragraph,
    Item,
    Quote,
    Code,
}

impl Block {
    pub fn points(self) -> u8 {
        match self {
            Self::Heading(level) => HEADING_POINTS[usize::from(level.clamp(1, 6) - 1)],
            Self::Code => CODE_POINTS,
            Self::Paragraph | Self::Item | Self::Quote => BODY_POINTS,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Default)]
pub struct Flow {
    blocks: Vec<Block>,
    block_ends: Vec<usize>,
    styles: Vec<Style>,
    run_ends: Vec<usize>,
    text: String,
}

pub struct Section<'a> {
    pub block: Block,
    pub text: &'a str,
    styles: &'a [Style],
    ends: &'a [usize],
    start: usize,
    source: &'a str,
}

impl<'a> Section<'a> {
    pub fn runs(&self) -> impl Iterator<Item = (Style, &'a str)> + use<'a> {
        let source = self.source;
        self.styles
            .iter()
            .zip(self.ends)
            .scan(self.start, move |start, (style, &end)| {
                let run = &source[*start..end];
                *start = end;
                Some((*style, run))
            })
    }
}

impl Flow {
    pub fn parse(markdown: &str) -> Self {
        let mut builder = Builder::default();
        Parser::new_ext(markdown, MARKDOWN_OPTIONS).for_each(|event| builder.feed(event));
        builder.close();
        builder.flow
    }

    pub fn sections(&self) -> impl Iterator<Item = Section<'_>> {
        self.blocks
            .iter()
            .zip(&self.block_ends)
            .scan(0, |first, (&block, &end)| {
                let runs = *first..end;
                *first = end;
                Some((block, runs))
            })
            .map(|(block, runs)| self.section(block, runs))
    }

    pub fn title(&self) -> &str {
        self.sections()
            .find(|section| matches!(section.block, Block::Heading(_)))
            .map_or(DEFAULT_TITLE, |section| section.text)
    }

    fn section(&self, block: Block, runs: Range<usize>) -> Section<'_> {
        let offset = |run: usize| run.checked_sub(1).map_or(0, |index| self.run_ends[index]);
        let (start, end) = (offset(runs.start), offset(runs.end));
        Section {
            block,
            text: &self.text[start..end],
            styles: &self.styles[runs.clone()],
            ends: &self.run_ends[runs],
            start,
            source: &self.text,
        }
    }
}

#[derive(Default)]
struct Builder {
    flow: Flow,
    pending: Option<Block>,
    open: bool,
    bold: u8,
    italic: u8,
}

impl Builder {
    fn feed(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(&tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.push(&text, self.style()),
            Event::Code(text) => self.push(
                &text,
                Style {
                    code: true,
                    ..self.style()
                },
            ),
            Event::SoftBreak => self.push(" ", self.style()),
            Event::HardBreak => self.push("\n", self.style()),
            _ => {}
        }
    }

    fn start(&mut self, tag: &Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.pending = u8::try_from(*level as usize).ok().map(Block::Heading);
            }
            Tag::CodeBlock(_) => self.pending = Some(Block::Code),
            Tag::Item => self.pending = Some(Block::Item),
            Tag::BlockQuote(_) => self.pending = Some(Block::Quote),
            Tag::Strong => self.bold += 1,
            Tag::Emphasis => self.italic += 1,
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::TableCell => self.push("\t", self.style()),
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::Item
            | TagEnd::BlockQuote(_)
            | TagEnd::TableHead
            | TagEnd::TableRow => self.close(),
            _ => {}
        }
    }

    fn style(&self) -> Style {
        Style {
            bold: self.bold > 0,
            italic: self.italic > 0,
            code: false,
        }
    }

    fn push(&mut self, text: &str, style: Style) {
        let flow = &mut self.flow;
        if !self.open {
            flow.blocks.push(self.pending.unwrap_or(Block::Paragraph));
            self.open = true;
        }
        flow.text.push_str(text);
        let block_start = flow.block_ends.last().copied().unwrap_or(0);
        match flow.run_ends.last_mut() {
            Some(end) if flow.styles.len() > block_start && flow.styles.last() == Some(&style) => {
                *end = flow.text.len();
            }
            _ => {
                flow.styles.push(style);
                flow.run_ends.push(flow.text.len());
            }
        }
    }

    fn close(&mut self) {
        if self.open {
            self.flow.block_ends.push(self.flow.styles.len());
            self.open = false;
        }
        self.pending = None;
    }
}
