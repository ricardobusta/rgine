use crate::Viewport;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PixelGrid {
    pub width: u32,
    pub height: u32,
    pub lock: PixelLock,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PixelLock {
    Width,
    Height,
    Fit,
    Expand,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Presentation {
    pub viewport: Viewport,
    pub scale: f64,
    pub left: u32,
    pub top: u32,
}

impl PixelGrid {
    /// A whole number of physical pixels per texel, except if even 1x won't fit.
    pub fn layout(self, surface: Viewport) -> Presentation {
        let sx = f64::from(surface.width) / f64::from(self.width);
        let sy = f64::from(surface.height) / f64::from(self.height);
        let ratio = match self.lock {
            PixelLock::Width => sx,
            PixelLock::Height => sy,
            PixelLock::Fit | PixelLock::Expand => sx.min(sy),
        };
        let scale = if ratio >= 1. { ratio.floor() } else { ratio };
        let axis = |size: u32, base: u32, free: bool, start: u32, end: u32| {
            let logical = if free {
                ((f64::from(size) / scale).floor() as u32).max(1)
            } else {
                base
            };
            let spare = size.saturating_sub((f64::from(logical) * scale).round() as u32);
            let offset = spare / 2;
            let inset = |n: u32| (f64::from(n) / scale).ceil() as u32;
            let first = inset(start.saturating_sub(offset)).min(logical - 1);
            let last = inset(end.saturating_sub(spare - offset)).min(logical - first - 1);
            (logical, offset, first, last)
        };
        let [t, r, b, l] = surface.insets;
        let (width, left, l, r) = axis(
            surface.width,
            self.width,
            matches!(self.lock, PixelLock::Height | PixelLock::Expand),
            l,
            r,
        );
        let (height, top, t, b) = axis(
            surface.height,
            self.height,
            matches!(self.lock, PixelLock::Width | PixelLock::Expand),
            t,
            b,
        );
        Presentation {
            viewport: Viewport {
                width,
                height,
                insets: [t, r, b, l],
            },
            scale,
            left,
            top,
        }
    }
}
