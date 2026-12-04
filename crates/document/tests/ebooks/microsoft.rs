use crunch_testing::{Format, insta};

use super::build::{le16, le32, le32s, le64, le64s, lzx_verbatim, markdown, put, utf16};

const FRAME: usize = 32_768;
const CONTENT: &str = "::DataSpace/Storage/MSCompressed/Content";
const CONTROL: &str = "::DataSpace/Storage/MSCompressed/ControlData";
const RESET_TABLE: &str = "::DataSpace/Storage/MSCompressed/Transform/{7FC28940-9D31-11D0-9B27-00A0C91E9C7C}/InstanceData/ResetTable";

fn encint(value: usize) -> Vec<u8> {
    let mut groups = vec![u8::try_from(value & 0x7f).expect("group")];
    let mut rest = value >> 7;
    while rest > 0 {
        groups.push(0x80 | u8::try_from(rest & 0x7f).expect("group"));
        rest >>= 7;
    }
    groups.reverse();
    groups
}

fn entries(files: &[(&str, usize, usize, usize)]) -> Vec<u8> {
    files.iter().fold(
        Vec::new(),
        |mut listing, &(name, section, offset, length)| {
            listing.extend(encint(name.len()));
            listing.extend_from_slice(name.as_bytes());
            for value in [section, offset, length] {
                listing.extend(encint(value));
            }
            listing
        },
    )
}

type Listing = Vec<(&'static str, usize, usize, usize)>;

fn stored(files: &[(&'static str, Vec<u8>)]) -> (Vec<u8>, Listing) {
    files.iter().fold(
        (Vec::new(), Vec::new()),
        |(mut content, mut listed), (name, data)| {
            listed.push((*name, 0, content.len(), data.len()));
            content.extend_from_slice(data);
            (content, listed)
        },
    )
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<html><head><title>{title}</title></head><body><h1>{title}</h1><p>{body}</p></body></html>"
    )
}

fn chm() -> Vec<u8> {
    let compressed = page("Compressed", "Decoded by the <b>LZX</b> verbatim path.");
    let mut frame = compressed.as_bytes().to_vec();
    frame.resize(FRAME, 0);
    let lzx = lzx_verbatim(&frame, 256);
    let mut control = le32(6).to_vec();
    control.extend_from_slice(b"LZXC");
    control.extend(le32s(&[2, 2, 2, 1, 0]));
    let mut table = [2, 1, 8, 0x28]
        .iter()
        .flat_map(|&value| le32(value))
        .collect::<Vec<u8>>();
    table.extend(le64s(&[compressed.len(), lzx.len(), FRAME, 0]));
    let hhc = r#"<HTML><BODY><UL><LI><OBJECT type="text/sitemap"><param name="Name" value="A"><param name="Local" value="a.htm"></OBJECT><LI><OBJECT type="text/sitemap"><PARAM NAME="Local" VALUE="sub/b.htm#top"></OBJECT></UL></BODY></HTML>"#;
    let (content, mut listed) = stored(&[
        ("/toc.hhc", hhc.as_bytes().to_vec()),
        (
            "/sub/b.htm",
            page("Stored", "Read from the uncompressed section.").into_bytes(),
        ),
        (CONTENT, lzx),
        (CONTROL, control),
        (RESET_TABLE, table),
    ]);
    listed.insert(0, ("/a.htm", 1, 0, compressed.len()));
    let listing = entries(&listed);
    let mut chunk = vec![0; 4096];
    put(&mut chunk, 0, b"PMGL");
    put(&mut chunk, 0x14, &listing);
    put(&mut chunk, 4094, &le16(listed.len()));
    let (directory, chunks) = (0x78, 0x78 + 0x54);
    let mut file = vec![0; chunks];
    put(&mut file, 0, b"ITSF");
    put(&mut file, 4, &le32(3));
    put(&mut file, 8, &le32(0x60));
    put(&mut file, 0x48, &le64(directory));
    put(&mut file, 0x58, &le64(chunks + chunk.len()));
    put(&mut file, directory, b"ITSP");
    put(&mut file, directory + 0x10, &le32(chunk.len()));
    put(&mut file, directory + 0x2c, &le32(1));
    file.extend(chunk);
    file.extend(content);
    file
}

#[test]
fn chm_follows_the_table_of_contents() {
    insta::assert_snapshot!(markdown(&chm(), Format::Chm));
}

fn binary_html() -> Vec<u8> {
    let mut html = vec![0, 1, 74, 3, 4, b'a', b'b', b'c', 0];
    html.extend_from_slice(b"Hello ");
    html.extend_from_slice(&[0, 1, 8, 0]);
    html.extend_from_slice(b"bold");
    html.extend_from_slice(&[0, 2, 8]);
    html.extend_from_slice(b" world");
    html.extend_from_slice(&[0, 3, 17, 0]);
    html.extend_from_slice("caf\u{e9} \u{2014} 1 < 2".as_bytes());
    html.extend_from_slice(&[0, 2, 74, 0, 0x11, 1, 0]);
    html.extend_from_slice(b"Atom element");
    html.extend_from_slice(&[0, 2, 1]);
    html
}

fn lit(extra: &[(&'static str, Vec<u8>)]) -> Vec<u8> {
    let mut names = le16(0x3c).to_vec();
    names.extend_from_slice(&le16(1));
    names.extend_from_slice(&le16(12));
    names.extend(utf16("Uncompressed"));
    names.extend_from_slice(&[0, 0]);
    let mut manifest = b"\x04root".to_vec();
    manifest.extend_from_slice(&le32(1));
    manifest.extend_from_slice(&le32(0));
    manifest.extend_from_slice(b"\x04text\x08text.htm\x09text/html\0");
    (0..3).for_each(|_| manifest.extend_from_slice(&le32(0)));
    manifest.push(0);
    let mut atoms = le32(1).to_vec();
    atoms.extend_from_slice(b"\x05aside");
    atoms.extend_from_slice(&le32(0));
    let mut files = vec![
        ("::DataSpace/NameList", names),
        ("/manifest", manifest),
        ("/data/text/content", binary_html()),
        ("/data/text/atom", atoms),
    ];
    files.extend_from_slice(extra);
    let (content, listed) = stored(&files);
    let listing = entries(&listed);
    let chunk_size = 0x400;
    let mut chunk = vec![0; chunk_size];
    put(&mut chunk, 0, b"AOLL");
    put(&mut chunk, 4, &le32(chunk_size - 48 - listing.len()));
    put(&mut chunk, 48, &listing);
    put(&mut chunk, chunk_size - 2, &le16(listed.len()));
    let mut directory = vec![0; 32];
    put(&mut directory, 0, b"IFCM");
    put(&mut directory, 8, &le32(chunk_size));
    put(&mut directory, 24, &le32(1));
    directory.extend(chunk);
    let mut secondary = vec![0; 8 + 96];
    put(&mut secondary, 4, &le32(8));
    put(&mut secondary, 8, b"CAOL");
    put(&mut secondary, 12, &le32(2));
    put(&mut secondary, 56, b"ITSF");
    put(&mut secondary, 60, &le32(4));
    let directory_at = 40 + 5 * 16 + secondary.len();
    put(
        &mut secondary,
        56 + 16,
        &le32(directory_at + directory.len()),
    );
    let mut file = b"ITOLITLS".to_vec();
    file.extend(le32s(&[1, 40, 5, secondary.len()]));
    file.resize(40 + 5 * 16, 0);
    put(&mut file, 40 + 16, &le32(directory_at));
    put(&mut file, 40 + 16 + 8, &le32(directory.len()));
    file.extend(secondary);
    file.extend(directory);
    file.extend(content);
    file
}

#[test]
fn lit_decodes_binary_html() {
    insta::assert_snapshot!(markdown(&lit(&[]), Format::Lit));
}

#[test]
fn lit_with_drm_license_is_rejected() {
    let book = lit(&[("/DRMStorage/Licenses/EUL", vec![0; 8])]);
    insta::assert_snapshot!(markdown(&book, Format::Lit));
}
