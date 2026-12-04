use std::io::{Cursor, Write};

use cfb::CompoundFile;
use crunch_testing::{Format, insta};

fn svg(input: &[u8], from: Format) -> String {
    crunch_vector::convert(input, from, Format::Svg).map_or_else(
        |error| format!("error: {error}"),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn le32(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn riff(tag: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = tag.to_vec();
    bytes.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_le_bytes());
    bytes.extend_from_slice(body);
    if body.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

fn list(kind: [u8; 4], children: &[Vec<u8>]) -> Vec<u8> {
    let mut body = kind.to_vec();
    body.extend(children.concat());
    riff(*b"LIST", &body)
}

fn cdr_document() -> Vec<u8> {
    let mut loda = le32(&[60, 2, 20, 28, 1, 36, 52, 0x14, 0x1e]);
    loda.extend(le32(&[254_000, 127_000, 0, 0]));
    loda.extend(le32(&[7]));
    let mut fill = le32(&[7]);
    fill.extend_from_slice(&1u16.to_le_bytes());
    fill.extend_from_slice(&[0, 0]);
    fill.extend_from_slice(&5u16.to_le_bytes());
    fill.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    fill.extend_from_slice(&[0, 128, 255, 0]);
    let mut transform = le32(&[40, 1, 12, 16]);
    transform.extend_from_slice(&8u16.to_le_bytes());
    transform.extend_from_slice(&[0; 6]);
    transform.extend(
        [1.0f64, 0.0, 0.25 * 254_000.0, 0.0, 1.0, 0.0]
            .iter()
            .flat_map(|value| value.to_le_bytes()),
    );
    let config = le32(&[0, 508_000, 254_000]);
    let mut body = b"CDRA".to_vec();
    body.extend(riff(*b"mcfg", &config));
    body.extend(riff(*b"fild", &fill));
    body.extend(list(
        *b"page",
        &[list(
            *b"obj ",
            &[riff(*b"loda", &loda), riff(*b"trfd", &transform)],
        )],
    ));
    riff(*b"RIFF", &body)
}

#[test]
fn cdr_rectangle_with_fill_and_transform() {
    insta::assert_snapshot!(svg(&cdr_document(), Format::Cdr));
}

#[test]
fn cdr_x4_zip_reads_the_embedded_riff() {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(
            "content/riffData.cdr",
            zip::write::SimpleFileOptions::default(),
        )
        .expect("the test archive accepts a file");
    writer
        .write_all(&cdr_document())
        .expect("the test archive accepts data");
    let input = writer
        .finish()
        .expect("the test archive closes")
        .into_inner();
    assert_eq!(svg(&input, Format::Cdr), svg(&cdr_document(), Format::Cdr));
}

fn dib(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut bytes = le32(&[40, width, height]);
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend(le32(&[0, 0, 0, 0, 0, 0]));
    let row = usize::try_from(width * 3).unwrap_or(0).div_ceil(4) * 4;
    for _ in 0..height {
        let mut line: Vec<u8> = (0..width).flat_map(|_| [rgb[2], rgb[1], rgb[0]]).collect();
        line.resize(row, 0);
        bytes.extend(line);
    }
    bytes
}

#[test]
fn cdr_without_shapes_uses_the_disp_preview() {
    let mut preview = le32(&[0]);
    preview.extend(dib(2, 2, [0, 255, 0]));
    let mut body = b"CDRA".to_vec();
    body.extend(riff(*b"DISP", &preview));
    let output = svg(&riff(*b"RIFF", &body), Format::Cdr);
    assert!(
        output.contains("<image width=\"2\" height=\"2\""),
        "{output}"
    );
}

const DWG_SENTINEL: [u8; 16] = [
    0x1F, 0x25, 0x6D, 0x07, 0xD4, 0x36, 0x28, 0x28, 0x9D, 0x57, 0xCA, 0x3F, 0x9D, 0x44, 0x10, 0x2B,
];

#[test]
fn dwg_preview_bitmap() {
    let image = dib(4, 2, [255, 0, 0]);
    let mut input = b"AC1015".to_vec();
    input.resize(0x0D, 0);
    input.extend(le32(&[0x40]));
    input.resize(0x40, 0);
    input.extend_from_slice(&DWG_SENTINEL);
    let start = 0x40 + 16 + 5 + 2 * 9;
    input.extend(le32(&[u32::try_from(image.len() + 20).unwrap_or(0)]));
    input.push(2);
    input.push(1);
    input.extend(le32(&[u32::try_from(start).unwrap_or(0), 0]));
    input.push(2);
    input.extend(le32(&[
        u32::try_from(start).unwrap_or(0),
        u32::try_from(image.len()).unwrap_or(0),
    ]));
    input.extend(image);
    let output = svg(&input, Format::Dwg);
    assert!(
        output.contains("<image width=\"4\" height=\"2\""),
        "{output}"
    );
}

#[test]
fn dwg_without_preview_is_reported() {
    let mut input = b"AC1032".to_vec();
    input.resize(64, 0);
    insta::assert_snapshot!(svg(&input, Format::Dwg));
}

fn pointer(kind: u32, offset: usize, length: usize, format: u16) -> Vec<u8> {
    let mut bytes = le32(&[
        kind,
        0,
        u32::try_from(offset).unwrap_or(0),
        u32::try_from(length).unwrap_or(0),
    ]);
    bytes.extend_from_slice(&format.to_le_bytes());
    bytes
}

fn pointer_list(pointers: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = le32(&[8, 0, u32::try_from(pointers.len()).unwrap_or(0), 0]);
    bytes.extend(pointers.concat());
    bytes
}

fn chunk(kind: u32, id: u32, data: &[u8], trailer: usize) -> Vec<u8> {
    let mut bytes = le32(&[kind, id, 0, u32::try_from(data.len()).unwrap_or(0)]);
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(data);
    bytes.extend(vec![0; trailer]);
    bytes
}

fn unit_doubles(values: &[f64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| {
            let mut bytes = vec![0u8];
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes
        })
        .collect()
}

fn literal_compression(data: &[u8]) -> Vec<u8> {
    data.chunks(8)
        .flat_map(|group| {
            let mut bytes = vec![0xFF];
            bytes.extend_from_slice(group);
            bytes
        })
        .collect()
}

fn visio_document() -> Vec<u8> {
    let mut page_props = unit_doubles(&[4.0, 2.0, 0.0, 0.0, 1.0]);
    page_props.push(0);
    page_props.extend_from_slice(&1.0f64.to_le_bytes());
    let page_sheet = chunk(0x92, 1, &page_props, 4);
    let mut xform = unit_doubles(&[2.0, 1.0, 2.0, 1.0, 1.0, 0.5, 0.0]);
    xform.extend_from_slice(&[0, 0]);
    let mut line = unit_doubles(&[0.02]);
    line.extend_from_slice(&[0, 0, 0, 255, 0, 1]);
    let fill = [0u8, 255, 255, 0, 0, 0, 0, 0, 0, 0, 1];
    let mut shape = vec![0u8; 60];
    shape[10..14].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let mut shapes = chunk(0x48, 5, &shape, 0);
    shapes.extend(chunk(0x9b, 5, &xform, 0));
    shapes.extend(chunk(0x85, 5, &line, 0));
    shapes.extend(chunk(0x86, 5, &fill, 0));
    shapes.extend(chunk(0x89, 1, &[0], 0));
    shapes.extend(chunk(0x8a, 2, &unit_doubles(&[0.0, 0.0]), 0));
    shapes.extend(chunk(0x8b, 3, &unit_doubles(&[2.0, 0.0]), 0));
    shapes.extend(chunk(0x8c, 4, &unit_doubles(&[2.0, 1.0, 0.5]), 0));
    shapes.extend(chunk(0x8b, 5, &unit_doubles(&[0.0, 0.0]), 0));
    let shapes = literal_compression(&shapes);
    let mut document = b"Visio (TM) Drawing\r\n\0".to_vec();
    document.resize(0x1A, 0);
    document.push(11);
    document.resize(0x24, 0);
    let base = 0x24 + 18;
    let sheet_offset = base;
    let shapes_offset = sheet_offset + page_sheet.len();
    let page_children = pointer_list(&[
        pointer(0x46, sheet_offset, page_sheet.len(), 0xd0),
        pointer(0x48, shapes_offset, shapes.len(), 0xd2),
    ]);
    let page_offset = shapes_offset + shapes.len();
    let page_list = pointer_list(&[pointer(0x15, page_offset, page_children.len(), 0x51)]);
    let pages_offset = page_offset + page_children.len();
    let trailer = pointer_list(&[pointer(0x27, pages_offset, page_list.len(), 0x50)]);
    let trailer_offset = pages_offset + page_list.len();
    document.extend(pointer(0x14, trailer_offset, trailer.len(), 0x50));
    document.extend(page_sheet);
    document.extend(shapes);
    document.extend(page_children);
    document.extend(page_list);
    document.extend(trailer);
    document
}

fn compound(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut file = CompoundFile::create(Cursor::new(Vec::new())).expect("the test container opens");
    for (name, bytes) in streams {
        file.create_stream(name)
            .and_then(|mut stream| stream.write_all(bytes))
            .expect("the test container accepts a stream");
    }
    file.flush().expect("the test container flushes");
    file.into_inner().into_inner()
}

#[test]
fn vsd_shape_geometry_on_the_first_page() {
    let input = compound(&[("VisioDocument", visio_document())]);
    insta::assert_snapshot!(svg(&input, Format::Vsd));
}

#[test]
fn vsd_without_geometry_uses_the_summary_thumbnail() {
    let picture = dib(3, 3, [0, 0, 255]);
    let mut summary = vec![0u8; 0x2C];
    summary.extend(le32(&[0x30]));
    summary.resize(0x30, 0);
    summary.extend(le32(&[0, 1, 0x11, 16]));
    summary.extend_from_slice(&0x47u16.to_le_bytes());
    summary.extend_from_slice(&[0, 0]);
    summary.extend(le32(&[
        u32::try_from(picture.len() + 8).unwrap_or(0),
        0xFFFF_FFFF,
        8,
    ]));
    summary.extend(picture);
    let input = compound(&[
        ("VisioDocument", b"not a drawing".to_vec()),
        ("\u{5}SummaryInformation", summary),
    ]);
    let output = svg(&input, Format::Vsd);
    assert!(
        output.contains("<image width=\"3\" height=\"3\""),
        "{output}"
    );
}

#[test]
fn previews_rasterize_with_their_pixels() {
    let mut preview = le32(&[0]);
    preview.extend(dib(2, 2, [0, 255, 0]));
    let mut body = b"CDRA".to_vec();
    body.extend(riff(*b"DISP", &preview));
    let pixel = crunch_vector::convert(&riff(*b"RIFF", &body), Format::Cdr, Format::Png)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|picture| picture.to_rgba8().get_pixel(10, 10).0);
    assert_eq!(pixel, Some([0, 255, 0, 255]));
}
