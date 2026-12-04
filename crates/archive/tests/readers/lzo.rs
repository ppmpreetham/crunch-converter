use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crunch_archive::unpack;
use crunch_testing::Format;

use super::{open, sizes, survives_damage};

const SINGLE: &[u8] = include_bytes!("../fixtures/single.tar.lzo");
const PARTS: &[u8] = include_bytes!("../fixtures/multiple_parts.tar.lzo");
const COMPAT: &[u8] = include_bytes!("../fixtures/compat.tar.lzo");

fn names(input: &[u8]) -> Vec<String> {
    sizes(&open(input, Format::TarLzo))
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn lzop_keeps_the_stored_file_name() {
    let entries = open(SINGLE, Format::Lzo);
    let listed = sizes(&entries);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed.first().map(|(name, _)| name.as_str()),
        Some("test_read_filter_lzop.tar")
    );
    assert!(listed.iter().all(|(_, size)| size % 512 == 0));
}

#[test]
fn tar_lzo_lists_the_tar_members() {
    assert_eq!(names(SINGLE), ["d1/f2", "d1/f3", "d1/f1", "f1", "f2", "f3"]);
    assert_eq!(names(COMPAT), ["INSTALL"]);
}

#[test]
fn plain_tar_reads_and_survives_damage_without_hanging() {
    let tar = open(SINGLE, Format::Lzo)
        .iter()
        .map(|(_, content)| content.to_vec())
        .next()
        .unwrap_or_default();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let listed = unpack(&tar, Format::Tar).map(|entries| {
            sizes(&entries)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        });
        survives_damage(&tar, Format::Tar);
        let _ = sender.send(listed.map_err(|error| format!("{error:?}")));
    });
    let listed = receiver
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or_else(|_| panic!("the tar reader did not finish within 5 seconds"));
    assert_eq!(
        listed.as_deref(),
        Ok(["d1/f2", "d1/f3", "d1/f1", "f1", "f2", "f3"]
            .map(str::to_owned)
            .as_slice())
    );
}

#[test]
fn concatenated_lzop_members_are_joined() {
    let entries = open(PARTS, Format::TarLzo);
    assert_eq!(
        sizes(&entries),
        [
            ("file1".to_owned(), 19),
            ("file2".to_owned(), 262_144),
            ("file3".to_owned(), 19),
        ]
    );
}

#[test]
fn damaged_lzop_files_do_not_panic() {
    survives_damage(SINGLE, Format::Lzo);
    survives_damage(COMPAT, Format::Lzo);
}
