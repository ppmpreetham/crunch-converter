use crunch_archive::Entries;
use crunch_testing::Format;

use super::{open, sizes, survives_damage};

fn image(compressed: &[u8]) -> Vec<u8> {
    open(compressed, Format::Z)
        .iter()
        .next()
        .map(|(_, image)| image.to_vec())
        .unwrap_or_default()
}

fn read(compressed: &[u8]) -> Entries {
    open(&image(compressed), Format::Iso)
}

fn owned(expected: &[(&str, usize)]) -> Vec<(String, usize)> {
    expected
        .iter()
        .map(|&(name, size)| (name.to_owned(), size))
        .collect()
}

#[test]
fn joliet_names_are_used_when_there_is_no_rock_ridge() {
    let entries = read(include_bytes!("../fixtures/joliet.iso.Z"));
    assert_eq!(
        sizes(&entries),
        owned(&[
            ("hardlink", 6),
            ("long-joliet-file-name.textfile", 6),
            ("symlink", 0),
        ])
    );
    assert_eq!(
        entries.iter().next().map(|(_, content)| content),
        Some(&b"hello\n"[..])
    );
}

#[test]
fn rock_ridge_names_replace_short_names() {
    let entries = read(include_bytes!("../fixtures/rockridge.iso.Z"));
    assert_eq!(
        sizes(&entries),
        owned(&[
            ("file", 12_345_684),
            ("hardlink", 12_345_684),
            ("symlink", 0),
            ("symlink2", 0),
            ("symlink3", 0),
            ("symlink4", 0),
            ("symlink5", 0),
            ("symlink6", 0),
        ])
    );
}

#[test]
fn joliet_is_preferred_when_both_extensions_exist() {
    let entries = read(include_bytes!("../fixtures/joliet_rockridge.iso.Z"));
    assert_eq!(
        sizes(&entries),
        owned(&[
            ("hardlink", 6),
            ("long-joliet-file-name.textfile", 6),
            ("symlink", 0),
        ])
    );
}

#[test]
fn multi_extent_files_are_joined() {
    let entries = read(include_bytes!("../fixtures/multi_extent.iso.Z"));
    assert_eq!(sizes(&entries), owned(&[("file", 262_280)]));
    assert!(
        entries
            .iter()
            .all(|(_, content)| content.starts_with(b"head--head--head"))
    );
}

#[test]
fn directory_cycles_end() {
    let entries = read(include_bytes!("../fixtures/joliet_cycle.iso.Z"));
    assert_eq!(sizes(&entries), owned(&[("M/Y/D", 10), ("M/X/C", 10)]));
}

#[test]
fn damaged_images_do_not_panic() {
    survives_damage(
        &image(include_bytes!("../fixtures/joliet.iso.Z")),
        Format::Iso,
    );
}
