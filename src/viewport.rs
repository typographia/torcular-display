//! Backend-neutral page geometry: the page-to-device transform and the
//! viewport it belongs to.  No rasteriser types are involved, so the CPU,
//! wgpu and SVG backends share one definition of where a page lands.

use torcular_layout::PageBox;

/// A 2x3 affine transform in tiny-skia's row order:
/// x' = sx * x + kx * y + tx, y' = ky * x + sy * y + ty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub sx: f32,
    pub kx: f32,
    pub ky: f32,
    pub sy: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        sx: 1.0,
        kx: 0.0,
        ky: 0.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub const fn from_row(sx: f32, kx: f32, ky: f32, sy: f32, tx: f32, ty: f32) -> Self {
        Self {
            sx,
            kx,
            ky,
            sy,
            tx,
            ty,
        }
    }

    pub fn map(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.sx * x + self.kx * y + self.tx,
            self.ky * x + self.sy * y + self.ty,
        )
    }

    pub fn invert(&self) -> Option<Self> {
        let det = self.sx * self.sy - self.kx * self.ky;
        if det.abs() < f32::EPSILON {
            return None;
        }
        let sx = self.sy / det;
        let kx = -self.kx / det;
        let ky = -self.ky / det;
        let sy = self.sx / det;
        Some(Self {
            sx,
            kx,
            ky,
            sy,
            tx: -(sx * self.tx + kx * self.ty),
            ty: -(ky * self.tx + sy * self.ty),
        })
    }

    /// The six numbers in SVG matrix order (a b c d e f).
    pub fn as_svg(&self) -> [f32; 6] {
        [self.sx, self.ky, self.kx, self.sy, self.tx, self.ty]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// CropBox left, in points.
    pub x: f32,
    /// CropBox bottom, in points.
    pub y: f32,
    /// CropBox width, in points.
    pub width: f32,
    /// CropBox height, in points.
    pub height: f32,
    /// Device pixels per point.
    pub scale: f32,
    /// Page /Rotate in degrees, normalized to 0, 90, 180 or 270.
    pub rotate: i32,
}

impl Viewport {
    pub fn from_page_box(page: &PageBox, dpi: f32) -> Self {
        // /UserUnit scales the physical page size; apply it once at the
        // viewport boundary, never to layout coordinates.
        let user_unit = page.user_unit_micro as f32 / 1_000_000.0;
        let scale = dpi / 72.0 * user_unit;
        Self {
            x: page.crop.left as f32 / 1_000_000.0,
            y: page.crop.bottom as f32 / 1_000_000.0,
            width: page.crop.width() as f32 / 1_000_000.0,
            height: page.crop.height() as f32 / 1_000_000.0,
            scale,
            rotate: page.rotate.rem_euclid(360),
        }
    }

    pub fn pixel_width(&self) -> u32 {
        let width = if self.rotate == 90 || self.rotate == 270 {
            self.height
        } else {
            self.width
        };
        let pixels = width * self.scale;
        let nearest = pixels.round();
        let pixels = if (pixels - nearest).abs() < 1e-3 {
            nearest
        } else {
            pixels.ceil()
        };
        pixels.max(1.0) as u32
    }

    pub fn pixel_height(&self) -> u32 {
        let height = if self.rotate == 90 || self.rotate == 270 {
            self.width
        } else {
            self.height
        };
        let pixels = height * self.scale;
        let nearest = pixels.round();
        let pixels = if (pixels - nearest).abs() < 1e-3 {
            nearest
        } else {
            pixels.ceil()
        };
        pixels.max(1.0) as u32
    }

    /// The page-to-device transform for the requested bitmap, including the
    /// /Rotate 0/90/180/270 branch.  QA maps page-space boxes through the same
    /// transform the renderer paints with.
    pub fn transform(&self) -> Affine {
        // pdfium maps the page onto the *requested bitmap*:
        // CPDF_Page::GetDisplayMatrixForRect builds
        // [size_x / width, 0, 0, -size_y / height, 0, size_y] for an unrotated
        // page, so a 595.276 x 841.89 page rendered into 596 x 842 scales by
        // 1.0012 instead of 1.0, which decides glyph phases and origin
        // rounding at the fractional edges.
        if self.rotate == 0 {
            let sx = self.pixel_width() as f32 / self.width;
            let sy = self.pixel_height() as f32 / self.height;
            return Affine::from_row(
                sx,
                0.0,
                0.0,
                -sy,
                -self.x * sx,
                (self.y + self.height) * sy,
            );
        }
        // Rotated pages mix the two page axes, so the uniform dpi scale stays
        // until the rotation branch is measured against pdfium page by page.
        let scale = self.scale;
        let left = self.x * scale;
        let bottom = self.y * scale;
        let right = (self.x + self.width) * scale;
        let top = (self.y + self.height) * scale;
        match self.rotate {
            90 => Affine::from_row(0.0, scale, scale, 0.0, -bottom, -left),
            180 => Affine::from_row(-scale, 0.0, 0.0, scale, right, -bottom),
            _ => Affine::from_row(0.0, -scale, -scale, 0.0, top, right),
        }
    }
}
