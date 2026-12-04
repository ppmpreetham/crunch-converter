use crunch_archive::{Entries, convert, unpack};
use crunch_testing::{Format, indoc, insta};

const MAIL: &str = indoc!(
    "
    From: a@example.com
    To: b@example.com
    Subject: files
    Content-Type: multipart/mixed; boundary=\"cut\"

    --cut
    Content-Type: text/plain

    hello archive
    --cut
    Content-Type: text/csv
    Content-Disposition: attachment; filename=\"data.csv\"

    a,b
    1,2
    --cut--
    "
);

fn listing(entries: &Entries) -> String {
    entries
        .iter()
        .map(|(name, content)| format!("{name}: {}", String::from_utf8_lossy(content).trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn round_trip(to: Format) -> String {
    convert(MAIL.as_bytes(), Format::Eml, to)
        .and_then(|bytes| unpack(&bytes, to))
        .map_or_else(
            |error| format!("error: {error}"),
            |entries| listing(&entries),
        )
}

#[test]
fn mail_unpacks_into_body_and_attachments() {
    insta::assert_snapshot!(round_trip(Format::Zip));
}

#[test]
fn every_multi_file_format_keeps_all_entries() {
    let expected = round_trip(Format::Zip);
    for format in [
        Format::Tar,
        Format::TarGz,
        Format::TarBzip2,
        Format::TarXz,
        Format::TarZstd,
        Format::SevenZip,
        Format::TarSevenZip,
        Format::Cpio,
    ] {
        assert_eq!(round_trip(format), expected, "{format}");
    }
}

#[test]
fn stream_formats_hold_one_file() {
    let note = "From: a@example.com
Subject: note

only text
";
    for format in [
        Format::Gz,
        Format::Bzip2,
        Format::Xz,
        Format::Lzma,
        Format::Lz,
        Format::Zstd,
    ] {
        let entries = convert(note.as_bytes(), Format::Eml, format)
            .and_then(|bytes| unpack(&bytes, format))
            .map(|entries| listing(&entries));
        assert_eq!(
            entries
                .ok()
                .as_deref()
                .map(|text| text.ends_with("only text")),
            Some(true),
            "{format}"
        );
    }
}

#[test]
fn stream_formats_reject_many_files() {
    insta::assert_snapshot!(round_trip(Format::Gz));
}
