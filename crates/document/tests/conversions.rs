use crunch_testing::snapshot;

snapshot!(
    markdown_to_text,
    crunch_document::convert,
    Markdown -> Txt,
    "
    # Title

    Some **bold** and *italic* text.

    - first
    - second
    "
);

snapshot!(
    markdown_to_html,
    crunch_document::convert,
    Markdown -> Html,
    "
    # Report

    | a | b |
    |---|---|
    | 1 | 2 |
    "
);

snapshot!(
    markdown_to_tex,
    crunch_document::convert,
    Markdown -> Tex,
    "
    ## Costs & Fees

    Pay 100% of `$total` **now**.
    "
);

snapshot!(
    markdown_to_rst,
    crunch_document::convert,
    Markdown -> Rst,
    "
    # Guide

    Run `make` first.

        cargo build
    "
);

snapshot!(
    markdown_to_rtf,
    crunch_document::convert,
    Markdown -> Rtf,
    "
    # Notes

    Caf\u{e9} {braces} \\ *slash*
    "
);

snapshot!(
    markdown_to_fiction_book,
    crunch_document::convert,
    Markdown -> Fb2,
    "
    # Chapter One

    It was a **dark** night.
    "
);

snapshot!(
    text_escapes_markdown,
    crunch_document::convert,
    Txt -> Markdown,
    "
    # not a heading
    price: 5 * 3_000

    second paragraph
    "
);

snapshot!(
    tex_to_markdown,
    crunch_document::convert,
    Tex -> Markdown,
    r"
    \documentclass{article}
    \begin{document}
    \section{Intro}
    Hello \textbf{world} % comment
    and 50\% more.
    \begin{itemize}
    \item one
    \end{itemize}
    \end{document}
    "
);

snapshot!(
    abiword_to_markdown,
    crunch_document::convert,
    Abw -> Markdown,
    r#"
    <abiword><section>
    <p style="Heading 1">Title</p>
    <p>Body <c props="font-weight:bold">text</c>&amp; more</p>
    <p listid="1">item</p>
    </section></abiword>
    "#
);

snapshot!(
    fiction_book_to_markdown,
    crunch_document::convert,
    Fb2 -> Markdown,
    r#"
    <FictionBook><body><section>
    <title><p>Part One</p></title>
    <p>First <emphasis>line</emphasis>.</p>
    </section></body></FictionBook>
    "#
);

snapshot!(
    word_round_trip,
    crunch_document::convert,
    Markdown -> Docx -> Markdown,
    "
    # Heading

    Plain paragraph with **bold**.

    - listed
    "
);

snapshot!(
    open_document_round_trip,
    crunch_document::convert,
    Markdown -> Odt -> Markdown,
    "
    ## Section

    Text with a\\
    break.
    "
);

snapshot!(
    epub_round_trip,
    crunch_document::convert,
    Markdown -> Epub -> Markdown,
    "
    # Book

    A *short* story.
    "
);

snapshot!(
    markdown_to_pptx_is_rejected,
    crunch_document::convert,
    Markdown -> Pptx,
    "
    # nothing
    "
);
