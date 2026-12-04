use super::op::{FileOp, PaintOp};
use super::runtime::{Core, ImageSpec, needed};
use super::scanner::Encoding;
use super::value::{Fault, Key, Outcome, Span, Value};
use crate::config::PS_MAX_STRING;
use crate::geometry::Matrix;
use crate::number::to_i32;

pub const FONT_UNITS: f64 = 0.001;

pub enum ImageData {
    Ready(Vec<u8>),
    Pending,
}

impl Core<'_> {
    fn entry(&mut self, dict: usize, name: &str) -> Option<Value> {
        let id = self.memory.intern(name);
        self.memory.lookup(dict, Key::Name(id))
    }

    pub fn font_matrix(&mut self, font: usize) -> Matrix {
        self.entry(font, "FontMatrix")
            .and_then(|value| value.array().ok())
            .and_then(|span| self.read_matrix(span).ok())
            .unwrap_or(Matrix::scale(FONT_UNITS, FONT_UNITS))
    }

    pub fn font_name(&mut self, font: usize) -> String {
        self.entry(font, "FontName")
            .map(|name| self.memory.text(name))
            .unwrap_or_default()
    }

    pub fn string_text(&self, span: Span) -> String {
        self.memory
            .bytes(span)
            .iter()
            .map(|byte| char::from(*byte))
            .collect()
    }

    fn stored_matrix(&mut self, matrix: Matrix) -> Outcome<Value> {
        self.new_matrix(matrix)?;
        self.pop()
    }

    pub fn find_font(&mut self, key: Value) -> Outcome<usize> {
        let slot = self.memory.key(key)?;
        if let Some(Value::Dict(font)) = self.memory.lookup(self.fonts, slot) {
            return Ok(font);
        }
        let font = self.memory.new_dict()?;
        let matrix = self.stored_matrix(Matrix::scale(FONT_UNITS, FONT_UNITS))?;
        let text = self.memory.text(key);
        let name = Value::Name(self.memory.intern(&text), false);
        self.define(font, "FontName", name)?;
        self.define(font, "FontMatrix", matrix)?;
        self.define(font, "FontType", Value::Int(1))?;
        self.define(font, "FID", Value::Null)?;
        let encoding_name = self.memory.intern("StandardEncoding");
        if let Some(encoding) = self.resolve(encoding_name) {
            self.define(font, "Encoding", encoding)?;
        }
        self.memory.store(self.fonts, key, Value::Dict(font))?;
        Ok(font)
    }

    pub fn default_font(&mut self) -> Outcome<usize> {
        let name = Value::Name(self.memory.intern("Helvetica"), false);
        self.find_font(name)
    }

    pub fn transform_font(&mut self, font: usize, matrix: Matrix) -> Outcome<usize> {
        let scaled = self.font_matrix(font).then(matrix);
        let copy = self.memory.copy_dict(font)?;
        let stored = self.stored_matrix(scaled)?;
        self.define(copy, "FontMatrix", stored)?;
        Ok(copy)
    }

    pub fn define_font(&mut self) -> Outcome<()> {
        let font = self.pop()?;
        let key = self.pop()?;
        self.memory.store(self.fonts, key, font)?;
        self.push(font)
    }

    pub fn pop_font_matrix(&mut self) -> Outcome<Matrix> {
        match self.pop()? {
            Value::Array(span) => self.read_matrix(span),
            other => {
                let scale = other.number()?;
                Ok(Matrix::scale(scale, scale))
            }
        }
    }

    pub fn pop_color_space(&mut self) -> Outcome<usize> {
        let space = match self.pop()? {
            Value::Array(span) => self.memory.element(span, 0)?,
            other => other,
        };
        Ok(match self.memory.text(space).as_str() {
            "DeviceRGB" | "CalRGB" => 3,
            "DeviceCMYK" => 4,
            _ => 1,
        })
    }

    fn dict_number(&mut self, dict: usize, name: &str) -> Outcome<f64> {
        self.entry(dict, name)
            .ok_or(Fault::Undefined(name.to_owned()))?
            .number()
    }

    fn image_dict(&mut self, mask: bool, components: usize) -> Outcome<(ImageSpec, Value)> {
        let dict = self.pop()?.dict()?;
        let dimension = |value: f64| usize::try_from(to_i32(value).unwrap_or(0)).unwrap_or(0);
        let width = dimension(self.dict_number(dict, "Width")?);
        let height = dimension(self.dict_number(dict, "Height")?);
        let bits = if mask {
            1
        } else {
            dimension(self.dict_number(dict, "BitsPerComponent")?)
        };
        let matrix = self
            .entry(dict, "ImageMatrix")
            .ok_or(Fault::Undefined("ImageMatrix".into()))?
            .array()?;
        let matrix = self.read_matrix(matrix)?;
        let source = self
            .entry(dict, "DataSource")
            .ok_or(Fault::Undefined("DataSource".into()))?;
        let components = if mask { 1 } else { components };
        let spec = ImageSpec {
            width,
            height,
            bits,
            components,
            matrix,
            mask,
        };
        Ok((spec, source))
    }

    fn image_operands(&mut self, op: PaintOp, components: usize) -> Outcome<(ImageSpec, Value)> {
        let mask = op == PaintOp::ImageMask;
        if self.top_is_dict() {
            return self.image_dict(mask, components);
        }
        let (components, source) = if op == PaintOp::ColorImage {
            let components = self.pop_count()?;
            if self.pop()?.boolean()? {
                return Err(Fault::Unsupported("multiple image sources"));
            }
            (components, self.pop()?)
        } else {
            (1, self.pop()?)
        };
        let matrix = self.pop()?.array()?;
        let matrix = self.read_matrix(matrix)?;
        let bits = self.pop()?;
        let bits = if mask { 1 } else { bits.count()? };
        let height = self.pop_count()?;
        let width = self.pop_count()?;
        let spec = ImageSpec {
            width,
            height,
            bits,
            components,
            matrix,
            mask,
        };
        Ok((spec, source))
    }

    pub fn image_data(
        &mut self,
        op: PaintOp,
        components: usize,
    ) -> Outcome<(ImageSpec, ImageData)> {
        let (spec, source) = self.image_operands(op, components)?;
        let count = needed(&spec);
        if count > PS_MAX_STRING {
            return Err(Fault::Limit);
        }
        let data = match source {
            Value::File(encoding) => ImageData::Ready(self.read_source(encoding, count)),
            Value::String(span) => {
                let bytes = self.memory.bytes(span);
                let limit = if bytes.is_empty() { 0 } else { count };
                ImageData::Ready(bytes.iter().copied().cycle().take(limit).collect())
            }
            body if body.is_procedure() => {
                self.feed_image(spec, body)?;
                ImageData::Pending
            }
            _ => return Err(Fault::Type),
        };
        Ok((spec, data))
    }

    pub fn file(&mut self, op: FileOp) -> Outcome<()> {
        match op {
            FileOp::CurrentFile => self.push(Value::File(Encoding::Raw)),
            FileOp::ReadHexString | FileOp::ReadString | FileOp::ReadLine => self.read_into(op),
            FileOp::Filter => {
                let name = self.pop()?;
                if self.top_is_dict() {
                    self.pop()?;
                }
                let Value::File(_) = self.pop()? else {
                    return Err(Fault::Unsupported("filters on strings or procedures"));
                };
                let encoding = match self.memory.text(name).as_str() {
                    "ASCIIHexDecode" => Encoding::Hex,
                    "ASCII85Decode" => Encoding::Ascii85,
                    _ => return Err(Fault::Unsupported("filter")),
                };
                self.push(Value::File(encoding))
            }
        }
    }

    fn read_into(&mut self, op: FileOp) -> Outcome<()> {
        let target = self.pop()?.string()?;
        let Value::File(encoding) = self.pop()? else {
            return Err(Fault::Type);
        };
        let bytes = match (op, encoding) {
            (FileOp::ReadLine, _) => self.read_source_line(),
            (FileOp::ReadHexString, Encoding::Raw) => {
                self.read_source(Encoding::Hex, target.length)
            }
            _ => self.read_source(encoding, target.length),
        };
        let length = bytes.len().min(target.length);
        self.memory
            .set_bytes(target, 0, bytes.get(..length).unwrap_or_default())?;
        self.push(Value::String(target.prefix(length)))?;
        self.push(Value::Bool(
            op == FileOp::ReadLine || length == target.length,
        ))
    }
}
