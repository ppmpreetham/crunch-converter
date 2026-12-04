use crate::archive::Archive;
use crate::config::MAX_STYLE_DEPTH;

const STORAGE_TEXT: u32 = 3;
const STORAGE_PARAGRAPH_STYLES: u32 = 5;
const TABLE_ENTRIES: u32 = 1;
const ENTRY_INDEX: u32 = 1;
const ENTRY_OBJECT: u32 = 2;
const STYLE_SUPER: u32 = 1;
const STYLE_NAME: u32 = 1;
const STYLE_PARENT: u32 = 3;
const TITLE: &str = "Title";
const SUBTITLE: &str = "Subtitle";
const HEADING: &str = "Heading";
const PARAGRAPH_BREAKS: [char; 4] = ['\n', '\u{2029}', '\u{c}', '\u{4}'];
const LINE_BREAK: char = '\u{2028}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Paragraph,
    Heading(u8),
}

#[must_use]
pub fn paragraphs(archive: &Archive, storage: u64) -> Vec<(Role, String)> {
    let Some(message) = archive.message(storage) else {
        return Vec::new();
    };
    let text: String = message.strings(STORAGE_TEXT).collect();
    let styles: Vec<(usize, Role)> = message
        .message(STORAGE_PARAGRAPH_STYLES)
        .into_iter()
        .flat_map(|table| table.messages(TABLE_ENTRIES))
        .filter_map(|entry| {
            let index = usize::try_from(entry.varint(ENTRY_INDEX)?).ok()?;
            Some((index, role(archive, entry.reference(ENTRY_OBJECT)?)))
        })
        .collect();
    let mut start = 0;
    text.split(PARAGRAPH_BREAKS)
        .map(|paragraph| {
            let role = styles
                .iter()
                .take_while(|(index, _)| *index <= start)
                .last()
                .map_or(Role::Paragraph, |(_, role)| *role);
            start += paragraph.encode_utf16().count() + 1;
            (role, clean(paragraph))
        })
        .collect()
}

#[must_use]
pub fn plain(archive: &Archive, storage: u64) -> String {
    paragraphs(archive, storage)
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn role(archive: &Archive, style: u64) -> Role {
    let mut current = Some(style);
    (0..MAX_STYLE_DEPTH)
        .map_while(|_| {
            let base = archive.message(current?)?.message(STYLE_SUPER)?;
            current = base.reference(STYLE_PARENT);
            Some(base)
        })
        .find_map(|base| base.string(STYLE_NAME))
        .map_or(Role::Paragraph, classify)
}

fn classify(name: &str) -> Role {
    if name == TITLE {
        return Role::Heading(1);
    }
    if name == SUBTITLE {
        return Role::Heading(2);
    }
    name.strip_prefix(HEADING).map_or(Role::Paragraph, |level| {
        Role::Heading(level.trim().parse().unwrap_or(1))
    })
}

fn clean(paragraph: &str) -> String {
    paragraph
        .chars()
        .filter_map(|character| match character {
            LINE_BREAK => Some('\n'),
            '\t' => Some('\t'),
            other if other.is_control() || other == '\u{fffc}' => None,
            other => Some(other),
        })
        .collect()
}
