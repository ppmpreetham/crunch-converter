use crunch_testing::{Format, insta};

fn svg(input: &[u8], from: Format) -> String {
    crunch_vector::convert(input, from, Format::Svg).map_or_else(
        |error| format!("error: {error}"),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn record(function: u16, params: &[i16]) -> Vec<u8> {
    let words = u32::try_from(3 + params.len()).unwrap_or(0);
    let mut bytes = words.to_le_bytes().to_vec();
    bytes.extend_from_slice(&function.to_le_bytes());
    bytes.extend(params.iter().flat_map(|param| param.to_le_bytes()));
    bytes
}

fn wmf(records: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0x9AC6_CDD7_u32.to_le_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes.extend(
        [0i16, 0, 1000, 500]
            .iter()
            .flat_map(|value| value.to_le_bytes()),
    );
    bytes.extend_from_slice(&1000u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 6]);
    bytes.extend(
        [1u16, 9, 0x0300, 0, 0, 0, 0, 0, 0]
            .iter()
            .flat_map(|value| value.to_le_bytes()),
    );
    bytes.extend(records.concat());
    bytes.extend_from_slice(&record(0, &[]));
    bytes
}

#[test]
fn wmf_records_become_shapes() {
    let input = wmf(&[
        record(0x0103, &[8]),
        record(0x020C, &[500, 1000]),
        record(0x02FC, &[0, 0x00FF, 0x0000, 0]),
        record(0x012D, &[0]),
        record(0x02FA, &[0, 20, 0, 0x0000, 0x00FF]),
        record(0x012D, &[1]),
        record(0x041B, &[400, 900, 100, 100]),
        record(0x0418, &[300, 300, 100, 100]),
        record(0x0817, &[250, 500, 250, 700, 450, 800, 50, 400]),
        record(0x0325, &[3, 0, 0, 500, 250, 1000, 0]),
        record(0x01F0, &[0]),
        record(0x0214, &[50, 50]),
        record(0x0213, &[450, 950]),
    ]);
    insta::assert_snapshot!(svg(&input, Format::Wmf));
}

#[test]
fn wmf_text_uses_the_selected_font() {
    let mut font = vec![-40i16, 0, 0, 0, 700, 0, 0, 0, 0];
    let face = b"Arial\0\0\0";
    font.extend(
        face.as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair)),
    );
    let text = [2i16, i16::from_le_bytes(*b"Hi"), 200, 100];
    let input = wmf(&[
        record(0x02FB, &font),
        record(0x012D, &[0]),
        record(0x0209, &[0x00FF, 0]),
        record(0x012E, &[24]),
        record(0x0521, &text),
    ]);
    insta::assert_snapshot!(svg(&input, Format::Wmf));
}

#[test]
fn gdi_plus_wmf_fixture() {
    insta::assert_snapshot!(svg(include_bytes!("fixtures/shapes.wmf"), Format::Wmf));
}

#[test]
fn gdi_plus_emf_fixture() {
    insta::assert_snapshot!(svg(include_bytes!("fixtures/shapes.emf"), Format::Emf));
}

fn emf_record(kind: u32, body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + body.len()).unwrap_or(0);
    let mut bytes = kind.to_le_bytes().to_vec();
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(body);
    bytes
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn emf(records: &[Vec<u8>]) -> Vec<u8> {
    let mut header = words(&[0, 0, 99, 99, 0, 0, 2646, 2646]);
    header.extend_from_slice(&0x464D_4520_u32.to_le_bytes());
    header.extend(words(&[0x10000, 0, 0, 0, 0, 0, 0, 100, 100, 26, 26]));
    let mut bytes = emf_record(1, &header);
    bytes.extend(records.concat());
    bytes.extend(emf_record(14, &words(&[0, 0, 0])));
    bytes
}

#[test]
fn emf_world_transform_paths_and_beziers() {
    let mut xform: Vec<u8> = [2.0f32, 0.0, 0.0, 2.0, 5.0, 5.0]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    xform.extend_from_slice(&4u32.to_le_bytes());
    let input = emf(&[
        emf_record(36, &xform),
        emf_record(39, &words(&[1, 0, 0x0000_FF00, 0])),
        emf_record(37, &words(&[1])),
        emf_record(37, &words(&[0x8000_0008])),
        emf_record(19, &words(&[2])),
        emf_record(59, &[]),
        emf_record(27, &words(&[0, 0])),
        emf_record(5, &words(&[0, 0, 0, 0, 3, 10, 0, 20, 10, 20, 20])),
        emf_record(61, &[]),
        emf_record(60, &[]),
        emf_record(62, &words(&[0, 0, 0, 0])),
        emf_record(38, &words(&[2, 0, 2, 0, 0x00FF_0000])),
        emf_record(37, &words(&[2])),
        emf_record(37, &words(&[0x8000_0005])),
        emf_record(47, &words(&[20, 20, 40, 40, 40, 30, 30, 20])),
    ]);
    insta::assert_snapshot!(svg(&input, Format::Emf));
}

#[test]
fn emf_rejects_other_data() {
    insta::assert_snapshot!(svg(b"not a metafile at all, just text", Format::Emf));
}

fn cgm_element(class: u16, id: u16, params: &[u8]) -> Vec<u8> {
    let length = u16::try_from(params.len()).unwrap_or(0);
    let mut bytes = (class << 12 | id << 5 | length).to_be_bytes().to_vec();
    bytes.extend_from_slice(params);
    if params.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

fn be(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

#[test]
fn cgm_primitives_and_colours() {
    let mut input = cgm_element(0, 1, b"\x04demo");
    input.extend(cgm_element(2, 2, &be(&[1])));
    input.extend(cgm_element(2, 6, &be(&[0, 0, 1000, 500])));
    input.extend(cgm_element(0, 3, b"\x01p"));
    input.extend(cgm_element(0, 4, &[]));
    input.extend(cgm_element(5, 22, &be(&[1])));
    input.extend(cgm_element(5, 23, &[255, 0, 0]));
    input.extend(cgm_element(4, 11, &be(&[100, 100, 400, 300])));
    input.extend(cgm_element(5, 4, &[0, 0, 255]));
    input.extend(cgm_element(4, 1, &be(&[0, 0, 500, 250, 1000, 0])));
    input.extend(cgm_element(5, 22, &be(&[4])));
    input.extend(cgm_element(5, 30, &be(&[1])));
    input.extend(cgm_element(4, 12, &be(&[700, 250, 100])));
    input.extend(cgm_element(4, 13, &be(&[500, 400, 600, 450, 700, 400])));
    let mut text = be(&[100, 450, 1]);
    text.extend_from_slice(b"\x03CGM");
    input.extend(cgm_element(5, 15, &be(&[40])));
    input.extend(cgm_element(4, 4, &text));
    input.extend(cgm_element(0, 5, &[]));
    input.extend(cgm_element(0, 2, &[]));
    insta::assert_snapshot!(svg(&input, Format::Cgm));
}

#[test]
fn cgm_clear_text_is_reported() {
    insta::assert_snapshot!(svg(b"BEGMF 'x'; ENDMF;", Format::Cgm));
}

#[test]
fn metafiles_reach_the_raster_and_pdf_sinks() {
    let input = include_bytes!("fixtures/shapes.emf");
    let png = crunch_vector::convert(input, Format::Emf, Format::Png)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|picture| (picture.width(), picture.height()));
    assert_eq!(png, Some((1024, 612)));
    let pdf = crunch_vector::convert(input, Format::Wmf, Format::Pdf);
    assert!(pdf.is_err());
    let pdf = crunch_vector::convert(
        include_bytes!("fixtures/shapes.wmf"),
        Format::Wmf,
        Format::Pdf,
    )
    .unwrap_or_default();
    assert!(pdf.starts_with(b"%PDF"));
}
