//! Deterministic text/JSON dumps and a canonical hash for the display IR.
//!
//! The dump is the debugging surface used by the display command, the SVG
//! exporter tests and the GPU backend trace.  Output must not depend on map
//! iteration order or pointer values.

use serde_json::{json, Value};
use torcular_layout::Rect;

use crate::{BlendMode, DisplayList, DrawOp};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

struct Hasher(u64);

impl Hasher {
    fn new() -> Self {
        Self(FNV_OFFSET)
    }

    fn byte(&mut self, byte: u8) {
        self.0 ^= u64::from(byte);
        self.0 = self.0.wrapping_mul(FNV_PRIME);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.byte(*byte);
        }
    }

    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn f32(&mut self, value: f32) {
        // -0.0 and 0.0 hash alike; NaN payloads collapse to one canonical bit
        // pattern so a dump never depends on the platform's NaN choice.
        let bits = if value.is_nan() {
            f32::NAN.to_bits()
        } else if value == 0.0 {
            0.0f32.to_bits()
        } else {
            value.to_bits()
        };
        self.u32(bits);
    }

    fn bbox(&mut self, rect: &Rect) {
        self.u64(rect.left as u64);
        self.u64(rect.bottom as u64);
        self.u64(rect.right as u64);
        self.u64(rect.top as u64);
    }

    fn colour(&mut self, colour: Option<[f32; 4]>) {
        match colour {
            Some(values) => {
                self.byte(1);
                for value in values {
                    self.f32(value);
                }
            }
            None => self.byte(0),
        }
    }

    fn blend(&mut self, blend: BlendMode) {
        self.u32(blend as u32);
    }
}

fn hex_colour(colour: Option<[f32; 4]>) -> String {
    match colour {
        Some(values) => {
            let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                channel(values[0]),
                channel(values[1]),
                channel(values[2]),
                channel(values[3])
            )
        }
        None => "none".to_string(),
    }
}

fn fmt_bbox(rect: &Rect) -> String {
    format!(
        "[{:.1},{:.1},{:.1},{:.1}]",
        rect.left as f64 / 1.0e6,
        rect.bottom as f64 / 1.0e6,
        rect.right as f64 / 1.0e6,
        rect.top as f64 / 1.0e6
    )
}

fn kind(op: &DrawOp) -> &'static str {
    match op {
        DrawOp::Path { .. } => "Path",
        DrawOp::GlyphPath { .. } => "GlyphPath",
        DrawOp::Glyph { .. } => "Glyph",
        DrawOp::GlyphRun { .. } => "GlyphRun",
        DrawOp::Image { .. } => "Image",
        DrawOp::TilingPattern { .. } => "TilingPattern",
        DrawOp::Shading { .. } => "Shading",
        DrawOp::Group { .. } => "Group",
        DrawOp::CmykGroup { .. } => "CmykGroup",
        DrawOp::SoftMask { .. } => "SoftMask",
        DrawOp::StencilMask { .. } => "StencilMask",
        DrawOp::Clip { .. } => "Clip",
    }
}

fn bbox_of(op: &DrawOp) -> Option<Rect> {
    match op {
        DrawOp::Path { bbox, .. }
        | DrawOp::GlyphPath { bbox, .. }
        | DrawOp::Glyph { bbox, .. }
        | DrawOp::GlyphRun { bbox, .. }
        | DrawOp::Image { bbox, .. }
        | DrawOp::TilingPattern { bbox, .. }
        | DrawOp::Shading { bbox, .. }
        | DrawOp::StencilMask { bbox, .. }
        | DrawOp::Clip { bbox, .. } => Some(*bbox),
        // Group boundaries come from their children, not a stored rectangle.
        DrawOp::Group { .. } | DrawOp::CmykGroup { .. } | DrawOp::SoftMask { .. } => None,
    }
}

fn children(op: &DrawOp) -> Option<&[DrawOp]> {
    match op {
        DrawOp::Group { ops, .. }
        | DrawOp::SoftMask { ops, .. }
        | DrawOp::StencilMask { ops, .. }
        | DrawOp::Clip { ops, .. } => Some(ops),
        _ => None,
    }
}

fn detail(op: &DrawOp) -> String {
    match op {
        DrawOp::Path {
            fill,
            stroke,
            width,
            even_odd,
            glyph,
            blend,
            ..
        } => format!(
            "fill={} stroke={} w={width:.2} eo={even_odd} glyph={} blend={blend:?}",
            hex_colour(*fill),
            hex_colour(stroke.as_deref().copied()),
            glyph.is_some()
        ),
        DrawOp::GlyphPath {
            fill,
            blend,
            bbox,
            glyph,
            ..
        } => format!(
            "glyph-path fill={} blend={blend:?} origin=({},{}) bbox={}",
            hex_colour(*fill),
            glyph.origin.x as f64 / 1.0e6,
            glyph.origin.y as f64 / 1.0e6,
            fmt_bbox(bbox)
        ),
        DrawOp::Glyph {
            gid, fill, blend, ..
        } => format!("gid={gid} fill={} blend={blend:?}", hex_colour(Some(*fill))),
        DrawOp::GlyphRun {
            font,
            size,
            text,
            blend,
            ..
        } => format!("font={font} size={size:.2} text={text:?} blend={blend:?}"),
        DrawOp::Image {
            image,
            alpha,
            blend,
            ..
        } => format!(
            "{}x{} {:?} alpha={alpha:.2} blend={blend:?}",
            image.width, image.height, image.color_space
        ),
        DrawOp::TilingPattern {
            pattern,
            alpha,
            blend,
            ..
        } => format!(
            "step=({:.2},{:.2}) colored={} alpha={alpha:.2} blend={blend:?}",
            pattern.x_step, pattern.y_step, pattern.colored
        ),
        DrawOp::Shading { shading, alpha, .. } => format!(
            "kind={:?} alpha={alpha:.2} stops={}",
            shading.kind,
            shading.stops.len()
        ),
        DrawOp::Group {
            alpha,
            blend,
            isolated,
            knockout,
            gray,
            ..
        } => format!(
            "alpha={alpha:.2} blend={blend:?} isolated={isolated} knockout={knockout} gray={gray}"
        ),
        DrawOp::CmykGroup { alpha, blend, .. } => {
            format!("alpha={alpha:.2} blend={blend:?}")
        }
        DrawOp::SoftMask {
            luminance, blend, ..
        } => {
            format!("luminance={luminance} blend={blend:?}")
        }
        DrawOp::StencilMask { alpha, blend, .. } => {
            format!("alpha={alpha:.2} blend={blend:?}")
        }
        DrawOp::Clip {
            even_odd, stroke, ..
        } => {
            format!("eo={even_odd} stroke={}", stroke.is_some())
        }
    }
}

fn hash_op(op: &DrawOp, hasher: &mut Hasher) {
    hasher.bytes(kind(op).as_bytes());
    match bbox_of(op) {
        Some(rect) => {
            hasher.byte(1);
            hasher.bbox(&rect);
        }
        None => hasher.byte(0),
    }
    match op {
        DrawOp::Path {
            segments,
            fill,
            stroke,
            width,
            even_odd,
            blend,
            ..
        } => {
            hasher.u32(segments.len() as u32);
            for segment in segments {
                match segment {
                    crate::PathSegment::MoveTo(p) => {
                        hasher.byte(0);
                        hasher.u64(p.x as u64);
                        hasher.u64(p.y as u64);
                    }
                    crate::PathSegment::LineTo(p) => {
                        hasher.byte(1);
                        hasher.u64(p.x as u64);
                        hasher.u64(p.y as u64);
                    }
                    crate::PathSegment::CubicTo {
                        control1,
                        control2,
                        to,
                    } => {
                        hasher.byte(2);
                        for point in [control1, control2, to] {
                            hasher.u64(point.x as u64);
                            hasher.u64(point.y as u64);
                        }
                    }
                    crate::PathSegment::Close => hasher.byte(3),
                }
            }
            hasher.colour(*fill);
            hasher.colour(stroke.as_deref().copied());
            hasher.f32(*width);
            hasher.byte(u8::from(*even_odd));
            hasher.blend(*blend);
        }
        DrawOp::GlyphPath {
            outline,
            fill,
            blend,
            glyph,
            ..
        } => {
            let origin = glyph.origin;
            hasher.u64(outline.segments.len() as u64);
            for segment in &outline.segments {
                match segment {
                    crate::PathSegment::MoveTo(p) => {
                        hasher.byte(0);
                        hasher.u64(p.x.to_bits() as u64);
                        hasher.u64(p.y.to_bits() as u64);
                    }
                    crate::PathSegment::LineTo(p) => {
                        hasher.byte(1);
                        hasher.u64(p.x.to_bits() as u64);
                        hasher.u64(p.y.to_bits() as u64);
                    }
                    crate::PathSegment::CubicTo {
                        control1,
                        control2,
                        to,
                    } => {
                        hasher.byte(2);
                        for point in [control1, control2, to] {
                            hasher.u64(point.x.to_bits() as u64);
                            hasher.u64(point.y.to_bits() as u64);
                        }
                    }
                    crate::PathSegment::Close => hasher.byte(3),
                }
            }
            hasher.u64(origin.x as u64);
            hasher.u64(origin.y as u64);
            hasher.colour(*fill);
            hasher.blend(*blend);
            hasher.u64(glyph.shape);
        }
        DrawOp::Glyph {
            gid, fill, blend, ..
        } => {
            hasher.u32(*gid);
            hasher.colour(Some(*fill));
            hasher.blend(*blend);
        }
        DrawOp::GlyphRun {
            font,
            size,
            text,
            blend,
            ..
        } => {
            hasher.bytes(font.as_bytes());
            hasher.f32(*size as f32);
            hasher.bytes(text.as_bytes());
            hasher.blend(*blend);
        }
        DrawOp::Image {
            image,
            alpha,
            blend,
            ..
        } => {
            hasher.u32(image.width);
            hasher.u32(image.height);
            hasher.f32(*alpha);
            hasher.blend(*blend);
        }
        DrawOp::TilingPattern {
            pattern,
            alpha,
            blend,
            ..
        } => {
            hasher.f32(pattern.x_step);
            hasher.f32(pattern.y_step);
            hasher.f32(*alpha);
            hasher.blend(*blend);
        }
        DrawOp::Shading { shading, alpha, .. } => {
            hasher.f32(*alpha);
            for (offset, colour) in &shading.stops {
                hasher.f32(*offset);
                hasher.colour(Some(*colour));
            }
        }
        DrawOp::Group {
            alpha,
            blend,
            isolated,
            knockout,
            gray,
            ops,
        } => {
            hasher.f32(*alpha);
            hasher.blend(*blend);
            hasher.byte(u8::from(*isolated));
            hasher.byte(u8::from(*knockout));
            hasher.byte(u8::from(*gray));
            for child in ops {
                hash_op(child, hasher);
            }
        }
        DrawOp::CmykGroup {
            alpha,
            blend,
            cmy,
            k,
            ..
        } => {
            hasher.f32(*alpha);
            hasher.blend(*blend);
            for child in cmy.iter().chain(k.iter()) {
                hash_op(child, hasher);
            }
        }
        DrawOp::SoftMask {
            luminance,
            blend,
            ops,
            ..
        } => {
            hasher.byte(u8::from(*luminance));
            hasher.blend(*blend);
            for child in ops {
                hash_op(child, hasher);
            }
        }
        DrawOp::StencilMask {
            alpha, blend, ops, ..
        } => {
            hasher.f32(*alpha);
            hasher.blend(*blend);
            for child in ops {
                hash_op(child, hasher);
            }
        }
        DrawOp::Clip {
            segments,
            even_odd,
            ops,
            ..
        } => {
            hasher.u32(segments.len() as u32);
            hasher.byte(u8::from(*even_odd));
            for child in ops {
                hash_op(child, hasher);
            }
        }
    }
}

impl DisplayList {
    /// One line per op (children indented), deterministic across runs.
    pub fn dump_text(&self, max_depth: usize) -> String {
        fn walk(out: &mut String, ops: &[DrawOp], depth: usize, max_depth: usize) {
            use std::fmt::Write as _;
            for (index, op) in ops.iter().enumerate() {
                for _ in 0..depth {
                    out.push_str("  ");
                }
                let _ = write!(out, "#{index} {} bbox=", kind(op));
                match bbox_of(op) {
                    Some(rect) => {
                        let _ = write!(out, "{}", fmt_bbox(&rect));
                    }
                    None => out.push('-'),
                }
                let _ = writeln!(out, " {}", detail(op));
                if depth + 1 < max_depth {
                    if let Some(children) = children(op) {
                        walk(out, children, depth + 1, max_depth);
                    }
                }
            }
        }
        let mut out = String::new();
        walk(&mut out, &self.ops, 0, max_depth);
        out
    }

    /// Canonical hash of the op tree (stable across platforms and runs).
    pub fn hash(&self) -> u64 {
        fn walk(hasher: &mut Hasher, ops: &[DrawOp]) {
            for op in ops {
                hash_op(op, hasher);
            }
        }
        let mut hasher = Hasher::new();
        walk(&mut hasher, &self.ops);
        hasher.0
    }

    /// Op counts by kind, in a fixed order.
    pub fn stats(&self) -> Vec<(&'static str, usize)> {
        fn walk(counts: &mut Vec<(&'static str, usize)>, ops: &[DrawOp]) {
            for op in ops {
                let kind = kind(op);
                match counts.iter_mut().find(|(name, _)| *name == kind) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((kind, 1)),
                }
                if let Some(children) = children(op) {
                    walk(counts, children);
                }
            }
        }
        let mut counts = Vec::new();
        walk(&mut counts, &self.ops);
        counts
    }

    pub fn dump_json(&self) -> Value {
        fn walk(ops: &[DrawOp]) -> Vec<Value> {
            ops.iter()
                .enumerate()
                .map(|(index, op)| {
                    let bbox = bbox_of(op).map(|rect| {
                        json!([
                            rect.left as f64 / 1.0e6,
                            rect.bottom as f64 / 1.0e6,
                            rect.right as f64 / 1.0e6,
                            rect.top as f64 / 1.0e6
                        ])
                    });
                    let mut value = json!({
                        "index": index,
                        "kind": kind(op),
                        "bbox": bbox,
                        "detail": detail(op),
                    });
                    if let Some(children) = children(op) {
                        value["ops"] = Value::Array(walk(children));
                    }
                    value
                })
                .collect()
        }
        json!({
            "schema": "torcular.display.v1",
            "hash": format!("{:016x}", self.hash()),
            "ops": walk(&self.ops),
        })
    }
}
