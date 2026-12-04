use crunch_core::BoxError;

use super::zp::Zp;
use crate::config::{MAX_JB2_CELLS, MAX_JB2_RECORDS, MAX_PIXELS};

const BIG_POSITIVE: i32 = 262_142;
const BIG_NEGATIVE: i32 = -262_143;
const MAX_ALIGNMENT: isize = 15;
const DIRECT_CONTEXTS: usize = 1024;
const CROSS_CONTEXTS: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Record {
    Start,
    NewMark,
    NewMarkLibrary,
    NewMarkImage,
    MatchedRefine,
    MatchedRefineLibrary,
    MatchedRefineImage,
    MatchedCopy,
    NonMark,
    DictionaryOrReset,
    Comment,
    End,
}

impl TryFrom<i32> for Record {
    type Error = BoxError;

    fn try_from(value: i32) -> Result<Self, BoxError> {
        Ok(match value {
            0 => Self::Start,
            1 => Self::NewMark,
            2 => Self::NewMarkLibrary,
            3 => Self::NewMarkImage,
            4 => Self::MatchedRefine,
            5 => Self::MatchedRefineLibrary,
            6 => Self::MatchedRefineImage,
            7 => Self::MatchedCopy,
            8 => Self::NonMark,
            9 => Self::DictionaryOrReset,
            10 => Self::Comment,
            11 => Self::End,
            _ => return Err("the jb2 record type is unknown".into()),
        })
    }
}

impl Record {
    fn allowed_in_dictionary(self) -> bool {
        matches!(
            self,
            Self::Start
                | Self::NewMarkLibrary
                | Self::MatchedRefineLibrary
                | Self::DictionaryOrReset
                | Self::Comment
                | Self::End
        )
    }

    fn joins_library(self) -> bool {
        matches!(
            self,
            Self::NewMark | Self::NewMarkLibrary | Self::MatchedRefine | Self::MatchedRefineLibrary
        )
    }

    fn is_blit(self) -> bool {
        matches!(
            self,
            Self::NewMark
                | Self::NewMarkImage
                | Self::MatchedRefine
                | Self::MatchedRefineImage
                | Self::NonMark
        )
    }
}

#[derive(Clone, Copy)]
pub struct ShapeView<'a> {
    pub width: usize,
    pub height: usize,
    pixels: &'a [u8],
}

impl ShapeView<'_> {
    pub fn ink(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.pixels
            .iter()
            .enumerate()
            .filter(|(_, pixel)| **pixel != 0)
            .map(|(index, _)| (index % self.width, index / self.width))
    }

    fn at(&self, x: isize, y: isize) -> usize {
        at(self.pixels, self.width, x, y)
    }

    fn bounds(&self) -> Bounds {
        let lit = |x: usize, y: usize| self.pixels.get(y * self.width + x).is_some_and(|p| *p != 0);
        let column = |x: usize| (0..self.height).any(|y| lit(x, y));
        let row = |y: usize| (0..self.width).any(|x| lit(x, y));
        let right = (0..self.width).rev().find(|x| column(*x));
        let top = (0..self.height).rev().find(|y| row(*y));
        let left = right.and_then(|right| (0..=right).find(|x| column(*x)));
        let bottom = top.and_then(|top| (0..=top).find(|y| row(*y)));
        let signed = |value: Option<usize>, empty: isize| {
            value
                .and_then(|value| isize::try_from(value).ok())
                .unwrap_or(empty)
        };
        Bounds {
            left: signed(left, 0),
            right: signed(right, -1),
            bottom: signed(bottom, 0),
            top: signed(top, -1),
        }
    }
}

fn at(pixels: &[u8], width: usize, x: isize, y: isize) -> usize {
    let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
        return 0;
    };
    if x >= width {
        return 0;
    }
    pixels
        .get(y * width + x)
        .map_or(0, |pixel| usize::from(*pixel))
}

#[derive(Clone, Copy)]
struct Bounds {
    left: isize,
    right: isize,
    bottom: isize,
    top: isize,
}

impl Bounds {
    fn width(self) -> isize {
        self.right - self.left + 1
    }

    fn height(self) -> isize {
        self.top - self.bottom + 1
    }
}

#[derive(Default)]
struct Shapes {
    widths: Vec<usize>,
    heights: Vec<usize>,
    starts: Vec<usize>,
    pixels: Vec<u8>,
}

impl Shapes {
    fn push(&mut self, width: usize, height: usize, pixels: &[u8]) {
        self.widths.push(width);
        self.heights.push(height);
        self.starts.push(self.pixels.len());
        self.pixels.extend_from_slice(pixels);
    }

    fn view(&self, index: usize) -> Option<ShapeView<'_>> {
        let (width, height, start) = (
            *self.widths.get(index)?,
            *self.heights.get(index)?,
            *self.starts.get(index)?,
        );
        Some(ShapeView {
            width,
            height,
            pixels: self.pixels.get(start..start + width * height)?,
        })
    }

    fn len(&self) -> usize {
        self.widths.len()
    }

    fn area(&self) -> usize {
        self.pixels.len()
    }
}

#[derive(Default)]
struct BoundsTable {
    left: Vec<isize>,
    right: Vec<isize>,
    bottom: Vec<isize>,
    top: Vec<isize>,
}

impl BoundsTable {
    fn push(&mut self, bounds: Bounds) {
        self.left.push(bounds.left);
        self.right.push(bounds.right);
        self.bottom.push(bounds.bottom);
        self.top.push(bounds.top);
    }

    fn get(&self, index: usize) -> Option<Bounds> {
        Some(Bounds {
            left: *self.left.get(index)?,
            right: *self.right.get(index)?,
            bottom: *self.bottom.get(index)?,
            top: *self.top.get(index)?,
        })
    }
}

pub struct Dictionary {
    shapes: Shapes,
    bounds: BoundsTable,
}

struct Library<'a> {
    available: Option<&'a Dictionary>,
    inherited: Option<&'a Dictionary>,
    shapes: Shapes,
    entries: Vec<usize>,
    bounds: BoundsTable,
}

impl<'a> Library<'a> {
    fn new(available: Option<&'a Dictionary>) -> Self {
        Self {
            available,
            inherited: None,
            shapes: Shapes::default(),
            entries: Vec::new(),
            bounds: BoundsTable::default(),
        }
    }

    fn attach(&mut self, count: usize) -> bool {
        self.inherited = self
            .available
            .filter(|dictionary| dictionary.shapes.len() == count);
        self.inherited.is_some()
    }

    fn inherited_count(&self) -> usize {
        self.inherited
            .map_or(0, |dictionary| dictionary.shapes.len())
    }

    fn shape(&self, index: usize) -> Option<ShapeView<'_>> {
        let base = self.inherited_count();
        match (index.checked_sub(base), self.inherited) {
            (Some(own), _) => self.shapes.view(own),
            (None, Some(dictionary)) => dictionary.shapes.view(index),
            (None, None) => None,
        }
    }

    fn entry_count(&self) -> usize {
        self.inherited_count() + self.entries.len()
    }

    fn entry(&self, index: usize) -> Option<(usize, Bounds)> {
        let base = self.inherited_count();
        match (index.checked_sub(base), self.inherited) {
            (Some(own), _) => Some((*self.entries.get(own)?, self.bounds.get(own)?)),
            (None, Some(dictionary)) => Some((index, dictionary.bounds.get(index)?)),
            (None, None) => None,
        }
    }

    fn add_shape(
        &mut self,
        width: usize,
        height: usize,
        pixels: &[u8],
        joins: bool,
    ) -> Result<usize, BoxError> {
        if self.shapes.area() + pixels.len() > MAX_PIXELS {
            return Err("the jb2 shapes are too large".into());
        }
        let index = self.inherited_count() + self.shapes.len();
        self.shapes.push(width, height, pixels);
        if joins {
            let bounds = self
                .shape(index)
                .ok_or("the jb2 shape is missing")?
                .bounds();
            self.entries.push(index);
            self.bounds.push(bounds);
        }
        Ok(index)
    }
}

#[derive(Default)]
struct Blits {
    left: Vec<isize>,
    bottom: Vec<isize>,
    shape: Vec<usize>,
}

pub struct Page<'a> {
    pub width: usize,
    pub height: usize,
    library: Library<'a>,
    blits: Blits,
}

impl Page<'_> {
    pub fn blits(&self) -> impl Iterator<Item = (isize, isize, ShapeView<'_>)> + '_ {
        self.blits
            .left
            .iter()
            .zip(&self.blits.bottom)
            .zip(&self.blits.shape)
            .filter_map(|((left, bottom), shape)| {
                Some((*left, *bottom, self.library.shape(*shape)?))
            })
    }

    pub fn blit_count(&self) -> usize {
        self.blits.shape.len()
    }
}

#[derive(Default)]
struct Roots {
    record_type: u32,
    match_index: u32,
    comment_length: u32,
    comment_byte: u32,
    inherited_count: u32,
    image_size: u32,
    absolute_width: u32,
    absolute_height: u32,
    absolute_x: u32,
    absolute_y: u32,
    relative_width: u32,
    relative_height: u32,
    same_row_x: u32,
    new_row_x: u32,
    same_row_y: u32,
    new_row_y: u32,
}

struct Numbers {
    bits: Vec<u8>,
    left: Vec<u32>,
    right: Vec<u32>,
}

#[derive(Clone, Copy)]
enum Phase {
    Sign,
    Magnitude,
    Bisect,
}

impl Numbers {
    fn new() -> Self {
        Self {
            bits: vec![0],
            left: vec![0],
            right: vec![0],
        }
    }

    fn reset(&mut self) {
        self.bits.truncate(1);
        self.left.truncate(1);
        self.right.truncate(1);
    }

    fn allocate(&mut self) -> Result<u32, BoxError> {
        if self.bits.len() >= MAX_JB2_CELLS {
            return Err("the jb2 number coder grew too large".into());
        }
        let index = u32::try_from(self.bits.len())?;
        self.bits.push(0);
        self.left.push(0);
        self.right.push(0);
        Ok(index)
    }

    fn child(&mut self, cell: usize, decision: bool) -> Result<usize, BoxError> {
        let side = if decision {
            &mut self.right
        } else {
            &mut self.left
        };
        let existing = *side.get(cell).ok_or("the jb2 number cell is missing")?;
        if existing != 0 {
            return Ok(usize::try_from(existing)?);
        }
        let fresh = self.allocate()?;
        let side = if decision {
            &mut self.right
        } else {
            &mut self.left
        };
        *side.get_mut(cell).ok_or("the jb2 number cell is missing")? = fresh;
        Ok(usize::try_from(fresh)?)
    }

    fn decode(
        &mut self,
        zp: &mut Zp,
        root: &mut u32,
        low: i32,
        high: i32,
    ) -> Result<i32, BoxError> {
        if *root == 0 {
            *root = self.allocate()?;
        }
        let (mut low, mut high, mut negative) = (low, high, false);
        let (mut cutoff, mut range, mut phase) = (0i32, -1i32, Phase::Sign);
        let mut cell = usize::try_from(*root)?;
        while range != 1 {
            let decision = low >= cutoff
                || (high >= cutoff && self.bits.get_mut(cell).is_some_and(|bit| zp.decode(bit)));
            cell = self.child(cell, decision)?;
            match phase {
                Phase::Sign => {
                    negative = !decision;
                    if negative {
                        (low, high) = (-high - 1, -low - 1);
                    }
                    (phase, cutoff) = (Phase::Magnitude, 1);
                }
                Phase::Magnitude if decision => cutoff = 2 * cutoff + 1,
                Phase::Magnitude => {
                    phase = Phase::Bisect;
                    range = (cutoff + 1) / 2;
                    cutoff = if range == 1 { 0 } else { cutoff - range / 2 };
                }
                Phase::Bisect => {
                    range /= 2;
                    cutoff += match (range != 1, decision) {
                        (true, true) => range / 2,
                        (true, false) => -(range / 2),
                        (false, true) => 0,
                        (false, false) => -1,
                    };
                }
            }
        }
        Ok(if negative { -cutoff - 1 } else { cutoff })
    }
}

#[derive(Default)]
struct Layout {
    started: bool,
    columns: i32,
    rows: i32,
    last_right: i32,
    last_bottom: i32,
    row_left: i32,
    row_bottom: i32,
    recent: [i32; 3],
    recent_position: usize,
}

impl Layout {
    fn start(&mut self, columns: i32, rows: i32) {
        *self = Self {
            started: true,
            columns,
            rows,
            row_bottom: rows,
            recent: [rows; 3],
            ..Self::default()
        };
    }

    fn remember(&mut self, bottom: i32) -> i32 {
        self.recent_position = (self.recent_position + 1) % 3;
        if let Some(slot) = self.recent.get_mut(self.recent_position) {
            *slot = bottom;
        }
        let mut sorted = self.recent;
        sorted.sort_unstable();
        sorted[1]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Dictionary,
    Image,
}

struct Decoder<'a> {
    zp: Zp<'a>,
    numbers: Numbers,
    roots: Roots,
    offset_type: u8,
    refinement: u8,
    direct: [u8; DIRECT_CONTEXTS],
    cross: [u8; CROSS_CONTEXTS],
    layout: Layout,
    mode: Mode,
    old_copy_bug: bool,
}

pub fn dictionary(data: &[u8]) -> Result<Dictionary, BoxError> {
    let (library, _, _) = Decoder::new(data, Mode::Dictionary, false).run(Library::new(None))?;
    Ok(Dictionary {
        shapes: library.shapes,
        bounds: library.bounds,
    })
}

pub fn page<'a>(
    data: &[u8],
    inherited: Option<&'a Dictionary>,
    old_copy_bug: bool,
) -> Result<Page<'a>, BoxError> {
    let mut decoder = Decoder::new(data, Mode::Image, old_copy_bug);
    let (library, blits, (width, height)) = decoder.run(Library::new(inherited))?;
    Ok(Page {
        width,
        height,
        library,
        blits,
    })
}

impl<'a> Decoder<'a> {
    fn new(data: &'a [u8], mode: Mode, old_copy_bug: bool) -> Self {
        Self {
            zp: Zp::new(data),
            numbers: Numbers::new(),
            roots: Roots::default(),
            offset_type: 0,
            refinement: 0,
            direct: [0; DIRECT_CONTEXTS],
            cross: [0; CROSS_CONTEXTS],
            layout: Layout::default(),
            mode,
            old_copy_bug,
        }
    }

    fn number(
        &mut self,
        pick: fn(&mut Roots) -> &mut u32,
        low: i32,
        high: i32,
    ) -> Result<i32, BoxError> {
        self.numbers
            .decode(&mut self.zp, pick(&mut self.roots), low, high)
    }

    fn run<'d>(
        &mut self,
        mut library: Library<'d>,
    ) -> Result<(Library<'d>, Blits, (usize, usize)), BoxError> {
        let mut blits = Blits::default();
        for _ in 0..MAX_JB2_RECORDS {
            if self.zp.overrun() {
                return Err("the jb2 stream is truncated".into());
            }
            let record = Record::try_from(self.number(|roots| &mut roots.record_type, 0, 11)?)?;
            if self.mode == Mode::Dictionary && !record.allowed_in_dictionary() {
                return Err("the jb2 dictionary holds a page record".into());
            }
            if record == Record::End {
                if !self.layout.started {
                    return Err("the jb2 stream has no start record".into());
                }
                let size = (
                    usize::try_from(self.layout.columns)?,
                    usize::try_from(self.layout.rows)?,
                );
                return Ok((library, blits, size));
            }
            self.record(record, &mut library, &mut blits)?;
        }
        Err("the jb2 stream has too many records".into())
    }

    fn record(
        &mut self,
        record: Record,
        library: &mut Library,
        blits: &mut Blits,
    ) -> Result<(), BoxError> {
        match record {
            Record::Start => self.start(),
            Record::DictionaryOrReset if self.layout.started => {
                self.numbers.reset();
                self.roots = Roots::default();
                Ok(())
            }
            Record::DictionaryOrReset => {
                let count = usize::try_from(self.number(
                    |roots| &mut roots.inherited_count,
                    0,
                    BIG_POSITIVE,
                )?)?;
                if count == 0 || library.attach(count) {
                    Ok(())
                } else {
                    Err("the jb2 shared dictionary is missing or does not match".into())
                }
            }
            Record::Comment => self.comment(),
            Record::MatchedCopy => self.copy(library, blits),
            _ => self.mark(record, library, blits),
        }
    }

    fn start(&mut self) -> Result<(), BoxError> {
        let columns = self.number(|roots| &mut roots.image_size, 0, BIG_POSITIVE)?;
        let rows = self.number(|roots| &mut roots.image_size, 0, BIG_POSITIVE)?;
        let empty = columns == 0 || rows == 0;
        match self.mode {
            Mode::Dictionary if columns != 0 || rows != 0 => {
                return Err("the jb2 dictionary has a page size".into());
            }
            Mode::Image if empty => return Err("the jb2 page is empty".into()),
            Mode::Image if area(usize::try_from(columns)?, usize::try_from(rows)?).is_err() => {
                return Err("the jb2 page is too large".into());
            }
            _ => {}
        }
        self.layout.start(columns, rows);
        if self.mode == Mode::Dictionary {
            self.layout.row_bottom = 0;
            self.layout.recent = [0; 3];
        }
        self.zp.decode(&mut self.refinement);
        Ok(())
    }

    fn comment(&mut self) -> Result<(), BoxError> {
        let length = self.number(|roots| &mut roots.comment_length, 0, BIG_POSITIVE)?;
        for _ in 0..length {
            self.number(|roots| &mut roots.comment_byte, 0, 255)?;
        }
        Ok(())
    }

    fn mark(
        &mut self,
        record: Record,
        library: &mut Library,
        blits: &mut Blits,
    ) -> Result<(), BoxError> {
        let (width, height, pixels) = match record {
            Record::NewMark | Record::NewMarkLibrary | Record::NewMarkImage | Record::NonMark => {
                let (width, height) = self.absolute_size()?;
                (width, height, self.direct(width, height))
            }
            _ => self.refine(library, record)?,
        };
        let shape = library.add_shape(width, height, &pixels, record.joins_library())?;
        if record.is_blit() {
            let (left, bottom) = if record == Record::NonMark {
                self.absolute_location(height)?
            } else {
                self.relative_location(width, height)?
            };
            blits.left.push(isize::try_from(left)?);
            blits.bottom.push(isize::try_from(bottom)?);
            blits.shape.push(shape);
        }
        Ok(())
    }

    fn refine(
        &mut self,
        library: &Library,
        record: Record,
    ) -> Result<(usize, usize, Vec<u8>), BoxError> {
        let (reference, bounds) = self.matched(library)?;
        let width = self.number(
            |roots| &mut roots.relative_width,
            BIG_NEGATIVE,
            BIG_POSITIVE,
        )?;
        let height = self.number(
            |roots| &mut roots.relative_height,
            BIG_NEGATIVE,
            BIG_POSITIVE,
        )?;
        let width = checked_size(bounds.width() + isize::try_from(width)?)?;
        let height = checked_size(bounds.height() + isize::try_from(height)?)?;
        area(width, height)?;
        if self.mode == Mode::Image && record == Record::MatchedRefineLibrary {
            return Ok((width, height, vec![0; width * height]));
        }
        let view = library
            .shape(reference)
            .ok_or("the jb2 reference shape is missing")?;
        let pixels = self.cross(width, height, view, bounds)?;
        Ok((width, height, pixels))
    }

    fn matched(&mut self, library: &Library) -> Result<(usize, Bounds), BoxError> {
        let last = i32::try_from(library.entry_count())? - 1;
        if last < 0 {
            return Err("the jb2 library is empty".into());
        }
        let index = self.number(|roots| &mut roots.match_index, 0, last)?;
        library
            .entry(usize::try_from(index)?)
            .ok_or_else(|| "the jb2 match index is out of range".into())
    }

    fn copy(&mut self, library: &Library, blits: &mut Blits) -> Result<(), BoxError> {
        let (shape, bounds) = self.matched(library)?;
        let view = library
            .shape(shape)
            .ok_or("the jb2 copied shape is missing")?;
        let (width, height) = if self.old_copy_bug {
            (view.width, view.height)
        } else {
            (
                usize::try_from(bounds.width())?,
                usize::try_from(bounds.height())?,
            )
        };
        let (left, bottom) = self.relative_location(width, height)?;
        blits.left.push(isize::try_from(left)? - bounds.left);
        blits.bottom.push(isize::try_from(bottom)? - bounds.bottom);
        blits.shape.push(shape);
        Ok(())
    }

    fn absolute_size(&mut self) -> Result<(usize, usize), BoxError> {
        let width = self.number(|roots| &mut roots.absolute_width, 0, BIG_POSITIVE)?;
        let height = self.number(|roots| &mut roots.absolute_height, 0, BIG_POSITIVE)?;
        let size = (
            checked_size(isize::try_from(width)?)?,
            checked_size(isize::try_from(height)?)?,
        );
        area(size.0, size.1)?;
        Ok(size)
    }

    fn absolute_location(&mut self, height: usize) -> Result<(i32, i32), BoxError> {
        if !self.layout.started {
            return Err("the jb2 stream has no start record".into());
        }
        let left = self.number(|roots| &mut roots.absolute_x, 1, self.layout.columns)?;
        let top = self.number(|roots| &mut roots.absolute_y, 1, self.layout.rows)?;
        Ok((left - 1, top - i32::try_from(height)?))
    }

    fn relative_location(&mut self, width: usize, height: usize) -> Result<(i32, i32), BoxError> {
        if !self.layout.started {
            return Err("the jb2 stream has no start record".into());
        }
        let (width, height) = (i32::try_from(width)?, i32::try_from(height)?);
        let (left, bottom) = if self.zp.decode(&mut self.offset_type) {
            let x = self.number(|roots| &mut roots.new_row_x, BIG_NEGATIVE, BIG_POSITIVE)?;
            let y = self.number(|roots| &mut roots.new_row_y, BIG_NEGATIVE, BIG_POSITIVE)?;
            let left = self.layout.row_left + x;
            let bottom = self.layout.row_bottom + y - height + 1;
            self.layout.row_left = left;
            self.layout.row_bottom = bottom;
            self.layout.last_bottom = bottom;
            self.layout.recent = [bottom; 3];
            self.layout.recent_position = 0;
            (left, bottom)
        } else {
            let x = self.number(|roots| &mut roots.same_row_x, BIG_NEGATIVE, BIG_POSITIVE)?;
            let y = self.number(|roots| &mut roots.same_row_y, BIG_NEGATIVE, BIG_POSITIVE)?;
            let left = self.layout.last_right + x;
            let bottom = self.layout.last_bottom + y;
            self.layout.last_bottom = self.layout.remember(bottom);
            (left, bottom)
        };
        self.layout.last_right = left + width - 1;
        Ok((left - 1, bottom - 1))
    }

    fn direct(&mut self, width: usize, height: usize) -> Vec<u8> {
        let mut pixels = vec![0u8; width * height];
        let (Ok(columns), Ok(rows)) = (isize::try_from(width), isize::try_from(height)) else {
            return pixels;
        };
        for y in (0..rows).rev() {
            let get = |pixels: &[u8], x: isize, dy: isize| at(pixels, width, x, y + dy);
            let mut context = (get(&pixels, -1, 2) << 9)
                | (get(&pixels, 0, 2) << 8)
                | (get(&pixels, 1, 2) << 7)
                | (get(&pixels, -2, 1) << 6)
                | (get(&pixels, -1, 1) << 5)
                | (get(&pixels, 0, 1) << 4)
                | (get(&pixels, 1, 1) << 3)
                | (get(&pixels, 2, 1) << 2);
            for x in 0..columns {
                let bit = self
                    .direct
                    .get_mut(context)
                    .is_some_and(|slot| self.zp.decode(slot));
                if let Some(pixel) = usize::try_from(y * columns + x)
                    .ok()
                    .and_then(|index| pixels.get_mut(index))
                {
                    *pixel = u8::from(bit);
                }
                context = ((context << 1) & 0x37a)
                    | (get(&pixels, x + 3, 1) << 2)
                    | (get(&pixels, x + 2, 2) << 7)
                    | usize::from(bit);
            }
        }
        pixels
    }

    fn cross(
        &mut self,
        width: usize,
        height: usize,
        reference: ShapeView,
        bounds: Bounds,
    ) -> Result<Vec<u8>, BoxError> {
        let mut pixels = vec![0u8; width * height];
        let (columns, rows) = (isize::try_from(width)?, isize::try_from(height)?);
        let shift_x = (columns / 2 - columns + 1) - (bounds.width() / 2 - bounds.right);
        let shift_y = (rows / 2 - rows + 1) - (bounds.height() / 2 - bounds.top);
        if shift_x.abs() > MAX_ALIGNMENT || shift_y.abs() > MAX_ALIGNMENT {
            return Err("the jb2 refinement is misaligned".into());
        }
        for y in (0..rows).rev() {
            let own = |pixels: &[u8], x: isize, dy: isize| at(pixels, width, x, y + dy);
            let other = |x: isize, dy: isize| reference.at(x + shift_x, y + shift_y + dy);
            let mut context = (own(&pixels, -1, 1) << 10)
                | (own(&pixels, 0, 1) << 9)
                | (own(&pixels, 1, 1) << 8)
                | (other(0, 1) << 6)
                | (other(-1, 0) << 5)
                | (other(0, 0) << 4)
                | (other(1, 0) << 3)
                | (other(-1, -1) << 2)
                | (other(0, -1) << 1)
                | other(1, -1);
            for x in 0..columns {
                let bit = self
                    .cross
                    .get_mut(context)
                    .is_some_and(|slot| self.zp.decode(slot));
                if let Some(pixel) = usize::try_from(y * columns + x)
                    .ok()
                    .and_then(|index| pixels.get_mut(index))
                {
                    *pixel = u8::from(bit);
                }
                let next = x + 1;
                context = ((context << 1) & 0x636)
                    | (own(&pixels, next + 1, 1) << 8)
                    | (other(next, 1) << 6)
                    | (other(next + 1, 0) << 3)
                    | other(next + 1, -1)
                    | (usize::from(bit) << 7);
            }
        }
        Ok(pixels)
    }
}

fn area(width: usize, height: usize) -> Result<usize, BoxError> {
    width
        .checked_mul(height)
        .filter(|area| *area <= MAX_PIXELS)
        .ok_or_else(|| "the jb2 bitmap is too large".into())
}

fn checked_size(value: isize) -> Result<usize, BoxError> {
    usize::try_from(value)
        .ok()
        .filter(|size| u16::try_from(*size).is_ok())
        .ok_or_else(|| "the jb2 shape size is out of range".into())
}
