use crunch_testing::{Format, snapshot};

snapshot!(
    dxf_to_svg,
    crunch_vector::convert,
    Dxf -> Svg,
    "
      0
    SECTION
      2
    ENTITIES
      0
    LINE
     10
    0.0
     20
    0.0
     11
    100.0
     21
    50.0
      0
    CIRCLE
     10
    50.0
     20
    25.0
     40
    10.0
      0
    ARC
     10
    0.0
     20
    0.0
     40
    20.0
     50
    0.0
     51
    270.0
      0
    ENDSEC
      0
    EOF
    "
);

snapshot!(
    svg_survives_gzip,
    crunch_vector::convert,
    Svg -> Svgz -> Svg,
    r#"
    <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>
    "#
);

snapshot!(
    text_is_not_svg,
    crunch_vector::convert,
    Svg -> Png,
    "
    plain words
    "
);

#[test]
fn small_drawings_render_at_a_readable_size() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"><rect width="16" height="8" fill="red"/></svg>"#;
    let size = crunch_vector::convert(svg, Format::Svg, Format::Png)
        .ok()
        .and_then(|png| image::load_from_memory(&png).ok())
        .map(|picture| (picture.width(), picture.height()));
    assert_eq!(size, Some((1024, 512)));
}
