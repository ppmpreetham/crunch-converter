use std::io::{Cursor, Write};

use crunch_testing::{Format, indoc, insta};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn svg(input: &[u8], from: Format) -> String {
    crunch_vector::convert(input, from, Format::Svg).map_or_else(
        |error| format!("error: {error}"),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .expect("the test archive accepts a file");
        writer
            .write_all(bytes)
            .expect("the test archive accepts data");
    }
    writer
        .finish()
        .expect("the test archive closes")
        .into_inner()
}

const RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="R1" Type="http://schemas.microsoft.com/xps/2005/06/fixedrepresentation" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#;
const SEQUENCE: &str = r#"<FixedDocumentSequence xmlns="http://schemas.microsoft.com/xps/2005/06"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#;
const DOCUMENT: &str = r#"<FixedDocument xmlns="http://schemas.microsoft.com/xps/2005/06"><PageContent Source="Pages/1.fpage"/><PageContent Source="Pages/2.fpage"/></FixedDocument>"#;

fn xps(page: &str) -> Vec<u8> {
    package(&[
        ("_rels/.rels", RELATIONSHIPS.as_bytes()),
        ("FixedDocumentSequence.fdseq", SEQUENCE.as_bytes()),
        ("Documents/1/FixedDocument.fdoc", DOCUMENT.as_bytes()),
        ("Documents/1/Pages/1.fpage", page.as_bytes()),
    ])
}

#[test]
fn xps_first_page_paths_glyphs_and_canvases() {
    let page = indoc!(
        r##"
        <FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06" xmlns:x="http://schemas.microsoft.com/xps/2005/06/resourcedictionary-key" Width="400" Height="300">
          <FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="b0" Color="#FF008000"/></ResourceDictionary></FixedPage.Resources>
          <Path Data="F1 M 10,10 L 110,10 110,60 10,60 Z" Fill="#FFFF0000" Stroke="#FF000000" StrokeThickness="2"/>
          <Canvas RenderTransform="2,0,0,2,150,20">
            <Path Fill="{StaticResource b0}">
              <Path.Data>
                <PathGeometry FillRule="NonZero">
                  <PathFigure StartPoint="0,0" IsClosed="true">
                    <PolyLineSegment Points="40,0 40,30"/>
                    <ArcSegment Point="0,0" Size="20,20" RotationAngle="0" IsLargeArc="false" SweepDirection="Clockwise"/>
                  </PathFigure>
                </PathGeometry>
              </Path.Data>
            </Path>
          </Canvas>
          <Glyphs OriginX="20" OriginY="200" FontRenderingEmSize="24" UnicodeString="{}Hello XPS" Fill="#FF0000FF" StyleSimulations="BoldSimulation"/>
        </FixedPage>
        "##
    );
    insta::assert_snapshot!(svg(&xps(page), Format::Xps));
}

#[test]
fn xps_without_a_sequence_is_rejected() {
    insta::assert_snapshot!(svg(&package(&[("readme.txt", b"hello")]), Format::Xps));
}

const STYLES: &str = indoc!(
    r##"
    <office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0">
      <office:styles>
        <style:default-style style:family="graphic"><style:graphic-properties draw:fill-color="#729fcf" svg:stroke-color="#3465a4"/></style:default-style>
        <style:style style:name="standard" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:stroke="solid"/></style:style>
      </office:styles>
      <office:automatic-styles>
        <style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="10cm" fo:page-height="5cm"/></style:page-layout>
      </office:automatic-styles>
      <office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1"/></office:master-styles>
    </office:document-styles>
    "##
);

const CONTENT: &str = indoc!(
    r##"
    <office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0">
      <office:automatic-styles>
        <style:style style:name="gr1" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:fill-color="#ff0000" svg:stroke-width="0.1cm"/></style:style>
        <style:style style:name="gr2" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:fill="none"/></style:style>
        <style:style style:name="P1" style:family="paragraph"><style:text-properties fo:color="#00ff00" fo:font-size="18pt" fo:font-weight="bold"/></style:style>
      </office:automatic-styles>
      <office:body>
        <office:drawing>
          <draw:page draw:name="page1" draw:master-page-name="Default">
            <draw:rect draw:style-name="gr1" svg:x="1cm" svg:y="1cm" svg:width="3cm" svg:height="2cm"><text:p text:style-name="P1">Box</text:p></draw:rect>
            <draw:ellipse draw:style-name="gr2" svg:x="5cm" svg:y="1cm" svg:width="2cm" svg:height="2cm" draw:kind="section" draw:start-angle="0" draw:end-angle="90"/>
            <draw:line draw:style-name="gr1" svg:x1="0cm" svg:y1="4cm" svg:x2="10cm" svg:y2="4cm"/>
            <draw:polygon draw:style-name="gr1" svg:x="8cm" svg:y="1cm" svg:width="1cm" svg:height="1cm" svg:viewBox="0 0 100 100" draw:points="0,100 50,0 100,100"/>
            <draw:path draw:style-name="gr2" svg:x="0cm" svg:y="0cm" svg:width="1cm" svg:height="1cm" svg:viewBox="0 0 10 10" svg:d="M0 0 C 5 0 10 5 10 10"/>
            <draw:custom-shape draw:style-name="gr1" draw:transform="rotate (0.5) translate (6cm 3cm)" svg:width="2cm" svg:height="1cm">
              <draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="rectangle" draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 Z N"/>
            </draw:custom-shape>
            <draw:frame svg:x="1cm" svg:y="3.5cm" svg:width="4cm" svg:height="1cm"><draw:text-box><text:p>Plain <text:span>text</text:span></text:p></draw:text-box></draw:frame>
          </draw:page>
          <draw:page draw:name="page2"><draw:rect svg:x="0cm" svg:y="0cm" svg:width="1cm" svg:height="1cm"/></draw:page>
        </office:drawing>
      </office:body>
    </office:document-content>
    "##
);

#[test]
fn odg_first_page_shapes_styles_and_text() {
    let input = package(&[
        ("mimetype", b"application/vnd.oasis.opendocument.graphics"),
        ("content.xml", CONTENT.as_bytes()),
        ("styles.xml", STYLES.as_bytes()),
    ]);
    insta::assert_snapshot!(svg(&input, Format::Odg));
}

#[test]
fn odd_without_drawing_falls_back_to_the_thumbnail() {
    let mut png = Vec::new();
    image::RgbImage::from_pixel(2, 1, image::Rgb([255, 0, 0]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("the test image encodes");
    let content = r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"><office:body><office:chart/></office:body></office:document-content>"#;
    let input = package(&[
        ("content.xml", content.as_bytes()),
        ("Thumbnails/thumbnail.png", &png),
    ]);
    let output = svg(&input, Format::Odd);
    assert!(
        output.contains("<image width=\"2\" height=\"1\""),
        "{output}"
    );
}

fn dwf_package(png: &[u8]) -> Vec<u8> {
    let manifest = r#"<dwf:Manifest xmlns:dwf="DWF-Manifest:6.0"><Sections><Section><Resources><Resource role="thumbnail" mime="image/png" href="com.autodesk.dwf.ePlot_1\thumb.png"/></Resources></Section></Sections></dwf:Manifest>"#;
    let mut bytes = b"(DWF V06.00)".to_vec();
    bytes.extend(package(&[
        ("manifest.xml", manifest.as_bytes()),
        ("com.autodesk.dwf.ePlot_1/thumb.png", png),
    ]));
    bytes
}

#[test]
fn dwf_packages_show_their_thumbnail() {
    let mut png = Vec::new();
    image::RgbImage::from_pixel(3, 2, image::Rgb([0, 0, 255]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("the test image encodes");
    let output = svg(&dwf_package(&png), Format::Dwf);
    assert!(
        output.contains("<image width=\"3\" height=\"2\""),
        "{output}"
    );
}

#[test]
fn dwfx_pages_render_as_xps() {
    let page = r##"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06" Width="100" Height="50"><Path Data="M 0,0 L 100,50" Stroke="#FF000000" StrokeThickness="1"/></FixedPage>"##;
    insta::assert_snapshot!(svg(&xps(page), Format::Dwf));
}

#[test]
fn old_dwf_streams_are_reported() {
    insta::assert_snapshot!(svg(b"(DWF V00.55)(W2D V00.55)", Format::Dwf));
}
