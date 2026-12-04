use crunch_core::BoxError;

use super::gdi::{ArcKind, Brush, Font, Gdi, Object, Pen, ansi};
use crate::bytes::{i16_le, slice, u16_le, u32_le};
use crate::config::MAX_RECORDS;
use crate::geometry::Point;
use crate::svg::{Rect, Rgb};

const PLACEABLE_KEY: u32 = 0x9AC6_CDD7;
const PLACEABLE_SIZE: usize = 22;
const SCREEN_DPI: f64 = 96.0;
const MM_ANISOTROPIC: u32 = 8;
const ETO_OPAQUE: u16 = 0x0002;
const ETO_CLIPPED: u16 = 0x0004;
const PATCOPY: u32 = 0x00F0_0021;

const META_EOF: u16 = 0x0000;
const META_SAVEDC: u16 = 0x001E;
const META_CREATEPALETTE: u16 = 0x00F7;
const META_SETMAPMODE: u16 = 0x0103;
const META_SETPOLYFILLMODE: u16 = 0x0106;
const META_RESTOREDC: u16 = 0x0127;
const META_SELECTOBJECT: u16 = 0x012D;
const META_SETTEXTALIGN: u16 = 0x012E;
const META_DIBCREATEPATTERNBRUSH: u16 = 0x0142;
const META_DELETEOBJECT: u16 = 0x01F0;
const META_CREATEPATTERNBRUSH: u16 = 0x01F9;
const META_SETTEXTCOLOR: u16 = 0x0209;
const META_SETWINDOWORG: u16 = 0x020B;
const META_SETWINDOWEXT: u16 = 0x020C;
const META_SETVIEWPORTORG: u16 = 0x020D;
const META_SETVIEWPORTEXT: u16 = 0x020E;
const META_OFFSETWINDOWORG: u16 = 0x020F;
const META_OFFSETVIEWPORTORG: u16 = 0x0211;
const META_LINETO: u16 = 0x0213;
const META_MOVETO: u16 = 0x0214;
const META_CREATEPENINDIRECT: u16 = 0x02FA;
const META_CREATEFONTINDIRECT: u16 = 0x02FB;
const META_CREATEBRUSHINDIRECT: u16 = 0x02FC;
const META_POLYGON: u16 = 0x0324;
const META_POLYLINE: u16 = 0x0325;
const META_SCALEWINDOWEXT: u16 = 0x0410;
const META_SCALEVIEWPORTEXT: u16 = 0x0412;
const META_ELLIPSE: u16 = 0x0418;
const META_RECTANGLE: u16 = 0x041B;
const META_TEXTOUT: u16 = 0x0521;
const META_POLYPOLYGON: u16 = 0x0538;
const META_ROUNDRECT: u16 = 0x061C;
const META_PATBLT: u16 = 0x061D;
const META_CREATEREGION: u16 = 0x06FF;
const META_ARC: u16 = 0x0817;
const META_PIE: u16 = 0x081A;
const META_CHORD: u16 = 0x0830;
const META_DIBBITBLT: u16 = 0x0940;
const META_EXTTEXTOUT: u16 = 0x0A32;
const META_DIBSTRETCHBLT: u16 = 0x0B41;
const META_STRETCHDIB: u16 = 0x0F43;

struct Player {
    gdi: Gdi,
    frame: Option<Rect>,
    placeable: bool,
}

fn value(params: &[u8], index: usize) -> Result<f64, BoxError> {
    Ok(f64::from(i16_le(params, index * 2)?))
}

fn point(params: &[u8], index: usize) -> Result<Point, BoxError> {
    Ok(Point::new(value(params, index + 1)?, value(params, index)?))
}

fn corners(params: &[u8], index: usize) -> Result<(Point, Point), BoxError> {
    Ok((
        Point::new(value(params, index + 3)?, value(params, index + 2)?),
        Point::new(value(params, index + 1)?, value(params, index)?),
    ))
}

fn point_list(params: &[u8], offset: usize, count: usize) -> Result<Vec<Point>, BoxError> {
    let bytes = slice(
        params,
        offset,
        count.checked_mul(4).ok_or("too many points")?,
    )?;
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pair| {
            let [x0, x1, y0, y1] = [pair[0], pair[1], pair[2], pair[3]];
            Point::new(
                f64::from(i16::from_le_bytes([x0, x1])),
                f64::from(i16::from_le_bytes([y0, y1])),
            )
        })
        .collect())
}

fn count(params: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::from(u16_le(params, offset)?))
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut player = Player {
        gdi: Gdi::new(SCREEN_DPI / 25.4),
        frame: None,
        placeable: false,
    };
    let mut offset = 0;
    if u32_le(input, 0)? == PLACEABLE_KEY {
        player.place(input)?;
        offset = PLACEABLE_SIZE;
    }
    let header_words = usize::from(u16_le(input, offset + 2)?);
    if !(9..=64).contains(&header_words) {
        return Err("this is not a Windows metafile".into());
    }
    offset += header_words * 2;
    for _ in 0..MAX_RECORDS {
        let words = usize::try_from(u32_le(input, offset)?)?;
        let function = u16_le(input, offset + 4)?;
        if function == META_EOF || words < 3 {
            break;
        }
        let length = words.checked_mul(2).ok_or("a record is too long")?;
        let end = offset.saturating_add(length).min(input.len());
        let params = input.get(offset + 6..end).unwrap_or_default();
        player.record(function, params)?;
        offset += length;
    }
    let frame = player.frame;
    player.gdi.finish(frame)
}

impl Player {
    fn place(&mut self, input: &[u8]) -> Result<(), BoxError> {
        let first = Point::new(value(input, 3)?, value(input, 4)?);
        let second = Point::new(value(input, 5)?, value(input, 6)?);
        let inch = f64::from(u16_le(input, 14)?);
        let scale = if inch > 0.0 { SCREEN_DPI / inch } else { 1.0 };
        let extent = Point::new(second.x - first.x, second.y - first.y);
        let device = Point::new(extent.x.abs() * scale, extent.y.abs() * scale);
        self.gdi.set_map_mode(MM_ANISOTROPIC);
        self.gdi.set_window_org(first);
        self.gdi.set_window_ext(extent);
        self.gdi.set_viewport_ext(device);
        self.frame = Some(Rect::spanning(Point::default(), device));
        self.placeable = true;
        Ok(())
    }

    fn record(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        if !matches!(function, META_LINETO | META_MOVETO) {
            self.gdi.flush()?;
        }
        match function {
            META_SAVEDC
            | META_RESTOREDC
            | META_SETMAPMODE
            | META_SETPOLYFILLMODE
            | META_SETTEXTALIGN
            | META_SETTEXTCOLOR
            | META_SETWINDOWORG
            | META_SETWINDOWEXT
            | META_SETVIEWPORTORG
            | META_SETVIEWPORTEXT
            | META_OFFSETWINDOWORG
            | META_OFFSETVIEWPORTORG
            | META_SCALEWINDOWEXT
            | META_SCALEVIEWPORTEXT => self.state(function, params),
            META_SELECTOBJECT
            | META_DELETEOBJECT
            | META_CREATEPENINDIRECT
            | META_CREATEBRUSHINDIRECT
            | META_CREATEFONTINDIRECT
            | META_CREATEPALETTE
            | META_CREATEPATTERNBRUSH
            | META_DIBCREATEPATTERNBRUSH
            | META_CREATEREGION => self.object(function, params),
            META_TEXTOUT | META_EXTTEXTOUT => self.text(function, params),
            META_DIBBITBLT | META_DIBSTRETCHBLT | META_STRETCHDIB | META_PATBLT => {
                self.bitmap(function, params)
            }
            _ => self.draw(function, params),
        }
    }

    fn state(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        let gdi = &mut self.gdi;
        match function {
            META_SAVEDC => gdi.save(),
            META_RESTOREDC => gdi.restore(i32::from(i16_le(params, 0)?)),
            META_SETMAPMODE if !self.placeable => gdi.set_map_mode(u32::from(u16_le(params, 0)?)),
            META_SETPOLYFILLMODE => gdi.set_fill_mode(u32::from(u16_le(params, 0)?)),
            META_SETTEXTALIGN => gdi.set_text_align(u32::from(u16_le(params, 0)?)),
            META_SETTEXTCOLOR => gdi.set_text_color(Rgb::colorref(u32_le(params, 0)?)),
            META_SETWINDOWORG => gdi.set_window_org(point(params, 0)?),
            META_SETWINDOWEXT => self.window_ext(point(params, 0)?),
            META_SETVIEWPORTORG => gdi.set_viewport_org(point(params, 0)?),
            META_SETVIEWPORTEXT => gdi.set_viewport_ext(point(params, 0)?),
            META_OFFSETWINDOWORG => gdi.offset_window_org(point(params, 0)?),
            META_OFFSETVIEWPORTORG => gdi.offset_viewport_org(point(params, 0)?),
            META_SCALEWINDOWEXT | META_SCALEVIEWPORTEXT => {
                let y = (value(params, 1)?, value(params, 0)?);
                let x = (value(params, 3)?, value(params, 2)?);
                if function == META_SCALEWINDOWEXT {
                    gdi.scale_window_ext(x, y);
                } else {
                    gdi.scale_viewport_ext(x, y);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn window_ext(&mut self, extent: Point) {
        self.gdi.set_window_ext(extent);
        if self.frame.is_none() && self.gdi.viewport_ext().is_none() {
            let device = Point::new(extent.x.abs(), extent.y.abs());
            self.gdi.set_viewport_ext(device);
            self.frame = Some(Rect::spanning(Point::default(), device));
        }
    }

    fn object(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        let gdi = &mut self.gdi;
        match function {
            META_SELECTOBJECT => gdi.select(u32::from(u16_le(params, 0)?)),
            META_DELETEOBJECT => gdi.delete(count(params, 0)?),
            META_CREATEPENINDIRECT => gdi.insert_free(Object::Pen(Pen::new(
                u32::from(u16_le(params, 0)?),
                value(params, 1)?,
                Rgb::colorref(u32_le(params, 6)?),
            )))?,
            META_CREATEBRUSHINDIRECT => gdi.insert_free(Object::Brush(Brush::new(
                u32::from(u16_le(params, 0)?),
                Rgb::colorref(u32_le(params, 2)?),
            )))?,
            META_CREATEFONTINDIRECT => gdi.insert_free(Object::Font(Font {
                height: value(params, 0)?,
                escapement: value(params, 2)?,
                weight: i32::from(i16_le(params, 8)?),
                italic: params.get(10).is_some_and(|italic| *italic != 0),
                face: ansi(params.get(18..).unwrap_or_default()),
            }))?,
            META_DIBCREATEPATTERNBRUSH | META_CREATEPATTERNBRUSH => {
                gdi.insert_free(Object::Brush(Brush { color: None }))?;
            }
            _ => gdi.insert_free(Object::Other)?,
        }
        Ok(())
    }

    fn draw(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        let gdi = &mut self.gdi;
        match function {
            META_MOVETO => gdi.move_to(point(params, 0)?),
            META_LINETO => gdi.line_to(&[point(params, 0)?]),
            META_POLYLINE => gdi.polyline(&point_list(params, 2, count(params, 0)?)?)?,
            META_POLYGON => gdi.polygons(&[point_list(params, 2, count(params, 0)?)?])?,
            META_POLYPOLYGON => gdi.polygons(&poly_polygon(params)?)?,
            META_RECTANGLE => {
                let (first, second) = corners(params, 0)?;
                gdi.rectangle(first, second)?;
            }
            META_ROUNDRECT => {
                let (first, second) = corners(params, 2)?;
                gdi.round_rect(first, second, point(params, 0)?)?;
            }
            META_ELLIPSE => {
                let (first, second) = corners(params, 0)?;
                gdi.ellipse(first, second)?;
            }
            META_ARC | META_PIE | META_CHORD => {
                let kind = match function {
                    META_PIE => ArcKind::Pie,
                    META_CHORD => ArcKind::Chord,
                    _ => ArcKind::Arc,
                };
                gdi.arc(
                    corners(params, 4)?,
                    (point(params, 2)?, point(params, 0)?),
                    kind,
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        if function == META_TEXTOUT {
            let length = count(params, 0)?;
            let padded = length + length % 2;
            let text = ansi(slice(params, 2, length)?);
            let at = point(params, usize::midpoint(2, padded))?;
            return self.gdi.text(at, &text);
        }
        let at = point(params, 0)?;
        let length = count(params, 4)?;
        let options = u16_le(params, 6)?;
        let start = if options & (ETO_OPAQUE | ETO_CLIPPED) == 0 {
            8
        } else {
            16
        };
        let text = ansi(slice(params, start, length)?);
        self.gdi.text(at, &text)
    }

    fn bitmap(&mut self, function: u16, params: &[u8]) -> Result<(), BoxError> {
        let (destination, dib) = match function {
            META_STRETCHDIB => (9, params.get(22..)),
            META_DIBSTRETCHBLT => (8, params.get(20..)),
            META_DIBBITBLT => (6, params.get(16..)),
            _ => {
                if u32_le(params, 0)? == PATCOPY {
                    let origin = point(params, 4)?;
                    let size = point(params, 2)?;
                    let end = Point::new(origin.x + size.x, origin.y + size.y);
                    self.gdi.fill_rect(origin, end)?;
                }
                return Ok(());
            }
        };
        let Some(dib) = dib.filter(|dib| dib.len() > 40) else {
            return Ok(());
        };
        let origin = point(params, destination)?;
        let size = point(params, destination - 2)?;
        self.gdi.image(dib, origin, size)
    }
}

fn poly_polygon(params: &[u8]) -> Result<Vec<Vec<Point>>, BoxError> {
    let polygons = count(params, 0)?;
    let mut offset = 2 + polygons * 2;
    (0..polygons)
        .map(|index| {
            let points = count(params, 2 + index * 2)?;
            let list = point_list(params, offset, points)?;
            offset += points * 4;
            Ok(list)
        })
        .collect()
}
