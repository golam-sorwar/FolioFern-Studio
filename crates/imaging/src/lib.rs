//! Pixel processing: decoding, geometry, colour, encoding and the size solver.
pub mod adjust;
pub mod assets;
mod avif;
pub mod backdrop;
mod bmff;
pub mod capture;
pub mod codec;
pub mod compare;
pub mod decode;
pub mod geometry;
pub mod hdr;
pub mod heic;
pub mod jpeg;
pub mod mask;
pub mod metadata;
pub mod network;
pub mod overlay;
mod psd;
pub mod scan;
pub mod solve;
#[cfg(any(target_os = "macos", windows))]
mod system;
pub mod tidy;
pub mod visual_diff;

use ff_core::{ColourPolicy, MetadataPolicy, Operation, OrientMode, OutputFacts, Result, Warning};
use image::DynamicImage;

/// Default ceiling for live decoded buffers in one worker.
pub const DEFAULT_BUDGET_MIB: u64 = 1536;

#[derive(Clone)]
pub struct Frame {
    /// Always `ImageRgba8` or `ImageRgba16`.
    pub image: DynamicImage,
    pub delay_ms: u32,
}

/// How often an animation plays. 0 means without end.
pub type Plays = u32;

/// A decoded picture together with everything needed to encode it faithfully.
#[derive(Clone)]
pub struct Picture {
    pub frames: Vec<Frame>,
    pub icc: Option<Vec<u8>>,
    /// The numbers stand for light beyond that of an ordinary screen.
    pub hdr: Option<hdr::Hdr>,
    pub exif: Option<Vec<u8>>,
    pub ppi: Option<f32>,
    pub source_format: String,
    /// Orientation still pending; reset to 1 once applied.
    pub orientation: u8,
    pub plays: Plays,
    /// Pixels differ from the source file.
    pub touched: bool,
    pub policy: MetadataPolicy,
    pub warnings: Vec<Warning>,
}

impl Picture {
    pub fn image(&self) -> &DynamicImage {
        &self.frames[0].image
    }
    pub fn size(&self) -> (u32, u32) {
        (self.image().width(), self.image().height())
    }
    pub fn has_alpha(&self) -> bool {
        self.frames.iter().any(|f| match &f.image {
            DynamicImage::ImageRgba8(i) => i.pixels().any(|p| p[3] != 255),
            DynamicImage::ImageRgba16(i) => i.pixels().any(|p| p[3] != u16::MAX),
            _ => false,
        })
    }
    pub fn warn(&mut self, code: &str, detail: impl Into<String>) {
        if !self.warnings.iter().any(|w| w.code == code) {
            self.warnings.push(Warning::new(code, detail));
        }
    }
    pub fn map(&mut self, f: impl Fn(&DynamicImage) -> Result<DynamicImage>) -> Result<()> {
        for fr in &mut self.frames {
            fr.image = f(&fr.image)?;
        }
        self.touched = true;
        Ok(())
    }
}

fn empty(format: &str) -> Picture {
    Picture {
        frames: vec![],
        icc: None,
        hdr: None,
        exif: None,
        ppi: None,
        source_format: format.into(),
        orientation: 1,
        plays: 0,
        touched: false,
        policy: MetadataPolicy::Preserve,
        warnings: vec![],
    }
}

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub facts: OutputFacts,
}

/// Applies one non-encoding step.
pub fn apply(pic: &mut Picture, op: &Operation) -> Result<()> {
    // Geometry and pixel edits always see upright pixels, once.
    if !matches!(
        op,
        Operation::Orient { .. } | Operation::Metadata { .. } | Operation::Density { .. }
    ) {
        geometry::orient(pic)?;
    }
    // Moving and scaling keep HDR. Everything else mixes in ordinary colours.
    if !matches!(
        op,
        Operation::Orient { .. }
            | Operation::Metadata { .. }
            | Operation::Density { .. }
            | Operation::Crop { .. }
            | Operation::Flip { .. }
    ) && !matches!(op, Operation::Resize { mode, .. } if *mode != ff_core::ResizeMode::Pad)
        && !matches!(op, Operation::Rotate { degrees, .. } if degrees % 90.0 == 0.0)
    {
        hdr::to_screen(pic)?;
    }
    match op {
        Operation::Orient { mode: OrientMode::Auto } => geometry::orient(pic),
        Operation::Orient {
            mode: OrientMode::Ignore,
        } => {
            pic.orientation = 1;
            pic.touched = true;
            Ok(())
        }
        Operation::Crop { x, y, width, height } => geometry::crop(pic, *x, *y, *width, *height),
        Operation::Resize { .. } => geometry::resize(pic, op),
        Operation::Canvas {
            width,
            height,
            anchor,
            background,
        } => geometry::canvas(pic, *width, *height, *anchor, background.as_deref()),
        Operation::Rotate { degrees, background } => geometry::rotate(pic, *degrees, background.as_deref()),
        Operation::Flip { axis } => {
            let h = *axis == ff_core::Axis::Horizontal;
            pic.map(|i| Ok(if h { i.fliph() } else { i.flipv() }))
        }
        Operation::Adjust { settings } => adjust::adjust(pic, settings),
        Operation::Obscure { areas, mode, colour } => adjust::obscure(pic, areas, *mode, colour.as_deref()),
        Operation::RemoveBackground { .. } | Operation::PictureOverlay { .. } | Operation::PickPage { .. } => Err(
            ff_core::FfError::invalid("this step needs more than the picture itself"),
        ),
        Operation::TextOverlay { .. } => overlay::text(pic, op),
        Operation::ShapeOverlay { .. } => overlay::shape(pic, op),
        Operation::StraightenPage { corners } => scan::straighten(pic, corners.as_deref()),
        Operation::CleanPage { look } => scan::clean(pic, *look),
        Operation::TidyPage {
            upright,
            level,
            edges,
            holes,
        } => {
            if *upright {
                return Err(ff_core::FfError::invalid(
                    "this step needs more than the picture itself",
                ));
            }
            tidy::tidy(pic, *level, *edges, *holes)
        }
        Operation::Density { ppi } => {
            if !(1.0..=10_000.0).contains(ppi) {
                return Err(ff_core::FfError::invalid("print resolution must be 1 to 10000 PPI"));
            }
            pic.ppi = Some(*ppi);
            Ok(())
        }
        Operation::Metadata { policy, colour } => {
            pic.policy = *policy;
            if *colour == ColourPolicy::Srgb || *policy == MetadataPolicy::Strip {
                metadata::to_srgb(pic)?;
            }
            Ok(())
        }
        other => Err(ff_core::FfError::invalid(format!(
            "{} is not an image step",
            other.name()
        ))),
    }
}
