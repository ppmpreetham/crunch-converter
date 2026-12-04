use crunch_core::BoxError;

use super::gdi::{ArcKind, Brush, Font, Gdi, Object, Pen, WorldMode, ansi};
use crate::bytes::{f32_le, i32_le, slice, u32_le, usize_le};
use crate::config::MAX_RECORDS;
use crate::geometry::{Matrix, Point};
use crate::svg::{Rect, Rgb};

const EMF_SIGNATURE: u32 = 0x464D_4520;
const DEFAULT_PIXELS_PER_MILLIMETRE: f64 = 96.0 / 25.4;
const ETO_GLYPH_INDEX: u32 = 0x10;
const PATCOPY: u32 = 0x00F0_0021;
const AD_CLOCKWISE: u32 = 2;

const EMR_HEADER: u32 = 1;
const EMR_POLYBEZIER: u32 = 2;
const EMR_POLYGON: u32 = 3;
const EMR_POLYLINE: u32 = 4;
const EMR_POLYBEZIERTO: u32 = 5;
const EMR_POLYLINETO: u32 = 6;
const EMR_POLYPOLYLINE: u32 = 7;
const EMR_POLYPOLYGON: u32 = 8;
const EMR_SETWINDOWEXTEX: u32 = 9;
const EMR_SETWINDOWORGEX: u32 = 10;
const EMR_SETVIEWPORTEXTEX: u32 = 11;
const EMR_SETVIEWPORTORGEX: u32 = 12;
const EMR_EOF: u32 = 14;
const EMR_SETMAPMODE: u32 = 17;
const EMR_SETPOLYFILLMODE: u32 = 19;
const EMR_SETTEXTALIGN: u32 = 22;
const EMR_SETTEXTCOLOR: u32 = 24;
const EMR_MOVETOEX: u32 = 27;
const EMR_SCALEVIEWPORTEXTEX: u32 = 31;
const EMR_SCALEWINDOWEXTEX: u32 = 32;
const EMR_SAVEDC: u32 = 33;
const EMR_RESTOREDC: u32 = 34;
const EMR_SETWORLDTRANSFORM: u32 = 35;
const EMR_MODIFYWORLDTRANSFORM: u32 = 36;
const EMR_SELECTOBJECT: u32 = 37;
const EMR_CREATEPEN: u32 = 38;
const EMR_CREATEBRUSHINDIRECT: u32 = 39;
const EMR_DELETEOBJECT: u32 = 40;
const EMR_ELLIPSE: u32 = 42;
const EMR_RECTANGLE: u32 = 43;
const EMR_ROUNDRECT: u32 = 44;
const EMR_CHORD: u32 = 46;
const EMR_PIE: u32 = 47;
const EMR_CREATEPALETTE: u32 = 49;
const EMR_LINETO: u32 = 54;
const EMR_ARCTO: u32 = 55;
const EMR_POLYDRAW: u32 = 56;
const EMR_SETARCDIRECTION: u32 = 57;
const EMR_BEGINPATH: u32 = 59;
const EMR_ENDPATH: u32 = 60;
const EMR_CLOSEFIGURE: u32 = 61;
const EMR_FILLPATH: u32 = 62;
const EMR_STROKEANDFILLPATH: u32 = 63;
const EMR_STROKEPATH: u32 = 64;
const EMR_SELECTCLIPPATH: u32 = 67;
const EMR_ABORTPATH: u32 = 68;
const EMR_BITBLT: u32 = 76;
const EMR_STRETCHBLT: u32 = 77;
const EMR_STRETCHDIBITS: u32 = 81;
const EMR_EXTCREATEFONTINDIRECTW: u32 = 82;
const EMR_EXTTEXTOUTA: u32 = 83;
const EMR_EXTTEXTOUTW: u32 = 84;
const EMR_POLYBEZIER16: u32 = 85;
const EMR_POLYGON16: u32 = 86;
const EMR_POLYLINE16: u32 = 87;
const EMR_POLYBEZIERTO16: u32 = 88;
const EMR_POLYLINETO16: u32 = 89;
const EMR_POLYPOLYLINE16: u32 = 90;
const EMR_POLYPOLYGON16: u32 = 91;
const EMR_POLYDRAW16: u32 = 92;
const EMR_CREATEMONOBRUSH: u32 = 93;
const EMR_CREATEDIBPATTERNBRUSHPT: u32 = 94;
const EMR_EXTCREATEPEN: u32 = 95;

const CONTINUATIONS: [u32; 10] = [
    EMR_MOVETOEX,
    EMR_LINETO,
    EMR_POLYLINETO,
    EMR_POLYBEZIERTO,
    EMR_POLYLINETO16,
    EMR_POLYBEZIERTO16,
    EMR_ARCTO,
    EMR_POLYDRAW,
    EMR_POLYDRAW16,
    EMR_CLOSEFIGURE,
];

#[derive(Clone, Copy)]
enum Width {
    Long,
    Short,
}

fn point(data: &[u8], offset: usize) -> Result<Point, BoxError> {
    Ok(Point::new(
        f64::from(i32_le(data, offset)?),
        f64::from(i32_le(data, offset + 4)?),
    ))
}

fn corners(data: &[u8], offset: usize) -> Result<(Point, Point), BoxError> {
    Ok((point(data, offset)?, point(data, offset + 8)?))
}

fn points(data: &[u8], offset: usize, count: usize, width: Width) -> Result<Vec<Point>, BoxError> {
    let size = match width {
        Width::Long => 8,
        Width::Short => 4,
    };
    let bytes = slice(
        data,
        offset,
        count.checked_mul(size).ok_or("too many points")?,
    )?;
    Ok(bytes
        .chunks_exact(size)
        .map(|pair| match width {
            Width::Long => Point::new(
                f64::from(i32::from_le_bytes([pair[0], pair[1], pair[2], pair[3]])),
                f64::from(i32::from_le_bytes([pair[4], pair[5], pair[6], pair[7]])),
            ),
            Width::Short => Point::new(
                f64::from(i16::from_le_bytes([pair[0], pair[1]])),
                f64::from(i16::from_le_bytes([pair[2], pair[3]])),
            ),
        })
        .collect())
}

fn xform(data: &[u8], offset: usize) -> Result<Matrix, BoxError> {
    let value = |index: usize| f32_le(data, offset + index * 4).map(f64::from);
    Ok(Matrix::new(
        value(0)?,
        value(1)?,
        value(2)?,
        value(3)?,
        value(4)?,
        value(5)?,
    ))
}

fn utf16(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0),
    )
    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}

fn frame(input: &[u8], pixels_per_millimetre: f64) -> Result<Option<Rect>, BoxError> {
    let scale = pixels_per_millimetre / 100.0;
    let (first, second) = corners(input, 24)?;
    let frame = Rect::spanning(
        Point::new(first.x * scale, first.y * scale),
        Point::new(second.x * scale, second.y * scale),
    );
    if frame.has_area() {
        return Ok(Some(frame));
    }
    let (first, second) = corners(input, 8)?;
    Ok(Some(Rect::spanning(
        first,
        Point::new(second.x + 1.0, second.y + 1.0),
    ))
    .filter(Rect::has_area))
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if u32_le(input, 0)? != EMR_HEADER || u32_le(input, 40)? != EMF_SIGNATURE {
        return Err("this is not an enhanced metafile".into());
    }
    let device = f64::from(i32_le(input, 72)?);
    let millimetres = f64::from(i32_le(input, 80)?);
    let pixels_per_millimetre = if device > 0.0 && millimetres > 0.0 {
        device / millimetres
    } else {
        DEFAULT_PIXELS_PER_MILLIMETRE
    };
    let frame = frame(input, pixels_per_millimetre)?;
    let mut gdi = Gdi::new(pixels_per_millimetre);
    let mut offset = 0;
    for _ in 0..MAX_RECORDS {
        let (Ok(kind), Ok(size)) = (u32_le(input, offset), usize_le(input, offset + 4)) else {
            break;
        };
        let Ok(data) = slice(input, offset, size) else {
            break;
        };
        if kind == EMR_EOF || size < 8 {
            break;
        }
        if !CONTINUATIONS.contains(&kind) {
            gdi.flush()?;
        }
        record(&mut gdi, kind, data)?;
        offset += size;
    }
    gdi.finish(frame)
}

fn record(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    match kind {
        EMR_SETWINDOWEXTEX..=EMR_SETVIEWPORTORGEX
        | EMR_SETMAPMODE
        | EMR_SETPOLYFILLMODE
        | EMR_SETTEXTALIGN
        | EMR_SETTEXTCOLOR
        | EMR_SCALEVIEWPORTEXTEX
        | EMR_SCALEWINDOWEXTEX
        | EMR_SAVEDC
        | EMR_RESTOREDC
        | EMR_SETWORLDTRANSFORM
        | EMR_MODIFYWORLDTRANSFORM
        | EMR_SETARCDIRECTION => state(gdi, kind, data),
        EMR_SELECTOBJECT
        | EMR_DELETEOBJECT
        | EMR_CREATEPEN
        | EMR_EXTCREATEPEN
        | EMR_CREATEBRUSHINDIRECT
        | EMR_CREATEMONOBRUSH
        | EMR_CREATEDIBPATTERNBRUSHPT
        | EMR_CREATEPALETTE
        | EMR_EXTCREATEFONTINDIRECTW => object(gdi, kind, data),
        EMR_BEGINPATH..=EMR_STROKEPATH | EMR_SELECTCLIPPATH | EMR_ABORTPATH => path(gdi, kind),
        EMR_EXTTEXTOUTA | EMR_EXTTEXTOUTW => text(gdi, kind, data),
        EMR_BITBLT | EMR_STRETCHBLT | EMR_STRETCHDIBITS => bitmap(gdi, kind, data),
        EMR_ELLIPSE..=EMR_PIE | EMR_ARCTO => shape(gdi, kind, data),
        _ => lines(gdi, kind, data),
    }
}

fn state(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let ratio = |offset: usize| -> Result<(f64, f64), BoxError> {
        Ok((
            f64::from(i32_le(data, offset)?),
            f64::from(i32_le(data, offset + 4)?),
        ))
    };
    match kind {
        EMR_SETWINDOWEXTEX => gdi.set_window_ext(point(data, 8)?),
        EMR_SETWINDOWORGEX => gdi.set_window_org(point(data, 8)?),
        EMR_SETVIEWPORTEXTEX => gdi.set_viewport_ext(point(data, 8)?),
        EMR_SETVIEWPORTORGEX => gdi.set_viewport_org(point(data, 8)?),
        EMR_SETMAPMODE => gdi.set_map_mode(u32_le(data, 8)?),
        EMR_SETPOLYFILLMODE => gdi.set_fill_mode(u32_le(data, 8)?),
        EMR_SETTEXTALIGN => gdi.set_text_align(u32_le(data, 8)?),
        EMR_SETTEXTCOLOR => gdi.set_text_color(Rgb::colorref(u32_le(data, 8)?)),
        EMR_SCALEVIEWPORTEXTEX => gdi.scale_viewport_ext(ratio(8)?, ratio(16)?),
        EMR_SCALEWINDOWEXTEX => gdi.scale_window_ext(ratio(8)?, ratio(16)?),
        EMR_SAVEDC => gdi.save(),
        EMR_RESTOREDC => gdi.restore(i32_le(data, 8)?),
        EMR_SETWORLDTRANSFORM => gdi.set_world(xform(data, 8)?),
        EMR_MODIFYWORLDTRANSFORM => {
            let mode = match u32_le(data, 32)? {
                1 => WorldMode::Identity,
                2 => WorldMode::Left,
                3 => WorldMode::Right,
                _ => WorldMode::Set,
            };
            gdi.modify_world(xform(data, 8)?, mode);
        }
        _ => gdi.set_arc_direction(u32_le(data, 8)? == AD_CLOCKWISE),
    }
    Ok(())
}

fn object(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let index = usize_le(data, 8)?;
    match kind {
        EMR_SELECTOBJECT => gdi.select(u32_le(data, 8)?),
        EMR_DELETEOBJECT => gdi.delete(index),
        EMR_CREATEPEN => gdi.insert(
            index,
            Object::Pen(Pen::new(
                u32_le(data, 12)?,
                f64::from(i32_le(data, 16)?),
                Rgb::colorref(u32_le(data, 24)?),
            )),
        )?,
        EMR_EXTCREATEPEN => gdi.insert(
            index,
            Object::Pen(Pen::new(
                u32_le(data, 28)?,
                f64::from(u32_le(data, 32)?),
                Rgb::colorref(u32_le(data, 40)?),
            )),
        )?,
        EMR_CREATEBRUSHINDIRECT => gdi.insert(
            index,
            Object::Brush(Brush::new(
                u32_le(data, 12)?,
                Rgb::colorref(u32_le(data, 16)?),
            )),
        )?,
        EMR_EXTCREATEFONTINDIRECTW => gdi.insert(
            index,
            Object::Font(Font {
                height: f64::from(i32_le(data, 12)?),
                escapement: f64::from(i32_le(data, 20)?),
                weight: i32_le(data, 28)?,
                italic: data.get(32).is_some_and(|italic| *italic != 0),
                face: utf16(data.get(40..104).unwrap_or_default()),
            }),
        )?,
        EMR_CREATEMONOBRUSH | EMR_CREATEDIBPATTERNBRUSHPT => {
            gdi.insert(index, Object::Brush(Brush { color: None }))?;
        }
        _ => gdi.insert(index, Object::Other)?,
    }
    Ok(())
}

fn path(gdi: &mut Gdi, kind: u32) -> Result<(), BoxError> {
    match kind {
        EMR_BEGINPATH => gdi.begin_path(),
        EMR_ENDPATH => gdi.end_path(),
        EMR_CLOSEFIGURE => gdi.close_figure(),
        EMR_FILLPATH => gdi.paint_path(true, false)?,
        EMR_STROKEANDFILLPATH => gdi.paint_path(true, true)?,
        EMR_STROKEPATH => gdi.paint_path(false, true)?,
        _ => gdi.abort_path(),
    }
    Ok(())
}

fn shape(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let (first, second) = corners(data, 8)?;
    match kind {
        EMR_ELLIPSE => gdi.ellipse(first, second),
        EMR_RECTANGLE => gdi.rectangle(first, second),
        EMR_ROUNDRECT => gdi.round_rect(first, second, point(data, 24)?),
        _ => {
            let arc = match kind {
                EMR_CHORD => ArcKind::Chord,
                EMR_PIE => ArcKind::Pie,
                EMR_ARCTO => ArcKind::ArcTo,
                _ => ArcKind::Arc,
            };
            gdi.arc((first, second), corners(data, 24)?, arc)
        }
    }
}

fn lines(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let width = if (EMR_POLYBEZIER16..=EMR_POLYDRAW16).contains(&kind) {
        Width::Short
    } else {
        Width::Long
    };
    match kind {
        EMR_MOVETOEX => gdi.move_to(point(data, 8)?),
        EMR_LINETO => gdi.line_to(&[point(data, 8)?]),
        EMR_POLYPOLYLINE | EMR_POLYPOLYGON | EMR_POLYPOLYLINE16 | EMR_POLYPOLYGON16 => {
            return poly_poly(gdi, kind, data, width);
        }
        EMR_POLYDRAW | EMR_POLYDRAW16 => {
            let count = usize_le(data, 24)?;
            let list = points(data, 28, count, width)?;
            let size = if matches!(width, Width::Long) { 8 } else { 4 };
            gdi.poly_draw(&list, slice(data, 28 + count * size, count)?);
        }
        EMR_POLYBEZIER..=EMR_POLYLINETO | EMR_POLYBEZIER16..=EMR_POLYLINETO16 => {
            let list = points(data, 28, usize_le(data, 24)?, width)?;
            match kind {
                EMR_POLYBEZIER | EMR_POLYBEZIER16 => gdi.bezier(&list)?,
                EMR_POLYGON | EMR_POLYGON16 => gdi.polygons(&[list])?,
                EMR_POLYLINE | EMR_POLYLINE16 => gdi.polyline(&list)?,
                EMR_POLYBEZIERTO | EMR_POLYBEZIERTO16 => gdi.bezier_to(&list),
                _ => gdi.line_to(&list),
            }
        }
        _ => {}
    }
    Ok(())
}

fn poly_poly(gdi: &mut Gdi, kind: u32, data: &[u8], width: Width) -> Result<(), BoxError> {
    let polygons = usize_le(data, 24)?;
    let counts = (0..polygons)
        .map(|index| usize_le(data, 32 + index * 4))
        .collect::<Result<Vec<_>, _>>()?;
    let size = if matches!(width, Width::Long) { 8 } else { 4 };
    let mut offset = 32 + polygons * 4;
    let lists = counts
        .iter()
        .map(|count| {
            let list = points(data, offset, *count, width)?;
            offset += count * size;
            Ok(list)
        })
        .collect::<Result<Vec<_>, BoxError>>()?;
    if matches!(kind, EMR_POLYPOLYGON | EMR_POLYPOLYGON16) {
        gdi.polygons(&lists)
    } else {
        lists.iter().try_for_each(|list| gdi.polyline(list))
    }
}

fn text(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let at = point(data, 36)?;
    let count = usize_le(data, 44)?;
    let offset = usize_le(data, 48)?;
    if u32_le(data, 52)? & ETO_GLYPH_INDEX != 0 {
        return Ok(());
    }
    let content = if kind == EMR_EXTTEXTOUTW {
        utf16(slice(
            data,
            offset,
            count.checked_mul(2).ok_or("the text is too long")?,
        )?)
    } else {
        ansi(slice(data, offset, count)?)
    };
    gdi.text(at, &content)
}

fn bitmap(gdi: &mut Gdi, kind: u32, data: &[u8]) -> Result<(), BoxError> {
    let origin = point(data, 24)?;
    let (extent, header, bits) = if kind == EMR_STRETCHDIBITS {
        (point(data, 72)?, 48, 56)
    } else {
        (point(data, 32)?, 84, 92)
    };
    let (header_offset, header_size) = (usize_le(data, header)?, usize_le(data, header + 4)?);
    if header_size == 0 {
        if kind != EMR_STRETCHDIBITS && u32_le(data, 40)? == PATCOPY {
            gdi.fill_rect(origin, Point::new(origin.x + extent.x, origin.y + extent.y))?;
        }
        return Ok(());
    }
    let (bits_offset, bits_size) = (usize_le(data, bits)?, usize_le(data, bits + 4)?);
    let mut dib = slice(data, header_offset, header_size)?.to_vec();
    dib.extend_from_slice(slice(data, bits_offset, bits_size)?);
    gdi.image(&dib, origin, extent)
}
