use crate::flow::{Block, Flow, Style};
use crate::markdown::{Kind, push_block};

const HEADINGS: [(&str, u8); 4] = [
    ("\\chapter", 1),
    ("\\section", 2),
    ("\\subsection", 3),
    ("\\subsubsection", 4),
];

pub fn read(tex: &str) -> String {
    let body = tex
        .split_once("\\begin{document}")
        .map_or(tex, |(_, body)| body);
    let body = body
        .split_once("\\end{document}")
        .map_or(body, |(body, _)| body);
    let (mut markdown, paragraph) = body.lines().map(str::trim).fold(
        (String::new(), String::new()),
        |(mut markdown, mut paragraph), line| {
            match classify(line) {
                Some((kind, rest)) => {
                    push_block(&mut markdown, Kind::Paragraph, &paragraph);
                    paragraph.clear();
                    push_block(&mut markdown, kind, &strip(rest));
                }
                None if line.is_empty() => {
                    push_block(&mut markdown, Kind::Paragraph, &paragraph);
                    paragraph.clear();
                }
                None => {
                    paragraph.push(' ');
                    paragraph.push_str(&strip(line));
                }
            }
            (markdown, paragraph)
        },
    );
    push_block(&mut markdown, Kind::Paragraph, &paragraph);
    markdown
}

fn classify(line: &str) -> Option<(Kind, &str)> {
    if line.starts_with("\\begin{") || line.starts_with("\\end{") {
        return Some((Kind::Paragraph, ""));
    }
    if let Some(rest) = line.strip_prefix("\\item") {
        return Some((Kind::Item, rest));
    }
    HEADINGS.iter().find_map(|(command, level)| {
        line.strip_prefix(command)
            .filter(|rest| rest.starts_with(['{', '*']))
            .map(|rest| (Kind::Heading(*level), rest.trim_start_matches('*')))
    })
}

fn strip(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '%' => break,
            '{' | '}' => {}
            '~' => text.push(' '),
            '\\' if characters.peek().is_some_and(char::is_ascii_alphabetic) => {
                while characters.next_if(char::is_ascii_alphabetic).is_some() {}
            }
            '\\' => text.extend(characters.next().filter(|next| *next != '\\')),
            other => text.push(other),
        }
    }
    text
}

pub fn write(flow: &Flow) -> String {
    let mut tex = String::from(
        "\\documentclass{article}\n\\usepackage[utf8]{inputenc}\n\\begin{document}\n\n",
    );
    flow.sections().for_each(|section| {
        let (open, close) = match section.block {
            Block::Heading(1) => ("\\section{", "}\n\n"),
            Block::Heading(2) => ("\\subsection{", "}\n\n"),
            Block::Heading(_) => ("\\subsubsection{", "}\n\n"),
            Block::Item => ("\\begin{itemize}\n\\item ", "\n\\end{itemize}\n\n"),
            Block::Quote => ("\\begin{quote}\n", "\n\\end{quote}\n\n"),
            Block::Code => ("\\begin{verbatim}\n", "\n\\end{verbatim}\n\n"),
            Block::Paragraph => ("", "\n\n"),
        };
        tex.push_str(open);
        match section.block {
            Block::Code => tex.push_str(section.text.trim_end()),
            _ => section
                .runs()
                .for_each(|(style, text)| push_run(&mut tex, style, text)),
        }
        tex.push_str(close);
    });
    tex.push_str("\\end{document}\n");
    tex
}

fn push_run(tex: &mut String, style: Style, text: &str) {
    let commands = [
        (style.bold, "\\textbf{"),
        (style.italic, "\\emph{"),
        (style.code, "\\texttt{"),
    ];
    let open = commands.iter().filter(|(enabled, _)| *enabled);
    let depth = open.clone().count();
    open.for_each(|(_, command)| tex.push_str(command));
    text.chars().for_each(|character| match character {
        '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
            tex.push('\\');
            tex.push(character);
        }
        '~' => tex.push_str("\\textasciitilde{}"),
        '^' => tex.push_str("\\textasciicircum{}"),
        '\\' => tex.push_str("\\textbackslash{}"),
        other => tex.push(other),
    });
    tex.extend(std::iter::repeat_n('}', depth));
}
