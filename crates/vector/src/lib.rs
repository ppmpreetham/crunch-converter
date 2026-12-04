mod bytes;
mod cad;
mod config;
mod drawing;
mod geometry;
mod metafile;
mod number;
mod package;
mod postscript;
mod render;
mod sketch;
mod svg;

use cad::{dwf, dwg, dxf};
use drawing::{cdr, vsd};
use metafile::{cgm, emf, wmf};
use package::{odd, odg, xps};
use postscript::{eps, ps};
use sketch::{sk, sk1};

use std::io::{Read, Write};

use crunch_core::{BoxError, ConvertError, Format};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

#[derive(Clone, Copy)]
enum Source {
    Svg,
    Svgz,
    Dxf,
    Wmf,
    Emf,
    Eps,
    Ps,
    Sk,
    Sk1,
    Xps,
    Odg,
    Odd,
    Cgm,
    Cdr,
    Vsd,
    Dwg,
    Dwf,
}

#[derive(Clone, Copy)]
enum Sink {
    Svg,
    Svgz,
    Pdf,
    Raster(Format),
}

fn source(format: Format) -> Option<Source> {
    match format {
        Format::Svg => Some(Source::Svg),
        Format::Svgz => Some(Source::Svgz),
        Format::Dxf => Some(Source::Dxf),
        Format::Wmf => Some(Source::Wmf),
        Format::Emf => Some(Source::Emf),
        Format::Eps => Some(Source::Eps),
        Format::Ps => Some(Source::Ps),
        Format::Sk => Some(Source::Sk),
        Format::Sk1 => Some(Source::Sk1),
        Format::Xps => Some(Source::Xps),
        Format::Odg => Some(Source::Odg),
        Format::Odd => Some(Source::Odd),
        Format::Cgm => Some(Source::Cgm),
        Format::Cdr => Some(Source::Cdr),
        Format::Vsd => Some(Source::Vsd),
        Format::Dwg => Some(Source::Dwg),
        Format::Dwf => Some(Source::Dwf),
        _ => None,
    }
}

fn sink(format: Format) -> Option<Sink> {
    match format {
        Format::Svg => Some(Sink::Svg),
        Format::Svgz => Some(Sink::Svgz),
        Format::Pdf => Some(Sink::Pdf),
        other => crunch_image::writes(other).then_some(Sink::Raster(other)),
    }
}

#[must_use]
pub fn reads(format: Format) -> bool {
    source(format).is_some()
}

#[must_use]
pub fn writes(format: Format) -> bool {
    sink(format).is_some()
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    let (Some(source), Some(sink)) = (source(from), sink(to)) else {
        return Err(ConvertError::Unsupported { from, to });
    };
    let svg = read(input, source).map_err(ConvertError::read(from))?;
    write(svg, sink).map_err(ConvertError::write(to))
}

fn read(input: &[u8], source: Source) -> Result<Vec<u8>, BoxError> {
    match source {
        Source::Svg => Ok(input.to_vec()),
        Source::Svgz => {
            let mut svg = Vec::new();
            GzDecoder::new(input).read_to_end(&mut svg)?;
            Ok(svg)
        }
        Source::Dxf => Ok(dxf::to_svg(input)?.into_bytes()),
        Source::Wmf => wmf::to_svg(input),
        Source::Emf => emf::to_svg(input),
        Source::Eps => eps::to_svg(input),
        Source::Ps => ps::to_svg(input),
        Source::Sk => sk::to_svg(input),
        Source::Sk1 => sk1::to_svg(input),
        Source::Xps => xps::to_svg(input),
        Source::Odg => odg::to_svg(input),
        Source::Odd => odd::to_svg(input),
        Source::Cgm => cgm::to_svg(input),
        Source::Cdr => cdr::to_svg(input),
        Source::Vsd => vsd::to_svg(input),
        Source::Dwg => dwg::to_svg(input),
        Source::Dwf => dwf::to_svg(input),
    }
}

fn write(svg: Vec<u8>, sink: Sink) -> Result<Vec<u8>, BoxError> {
    match sink {
        Sink::Svg => Ok(svg),
        Sink::Svgz => {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&svg)?;
            Ok(encoder.finish()?)
        }
        Sink::Pdf => render::pdf(&svg),
        Sink::Raster(format) => crunch_image::encode(&render::raster(&svg)?, format),
    }
}
