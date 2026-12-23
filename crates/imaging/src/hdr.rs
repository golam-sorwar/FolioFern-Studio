//! Pictures brighter than an ordinary screen. Their numbers stand for light, so they can't be shown or mixed with
//! ordinary colours before they were brought down to what a screen can do.
use crate::Picture;
use ff_core::Result;
use image::DynamicImage;

/// How the numbers of an HDR picture are to be read, with the code points of ITU-T H.273.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hdr {
    pub primaries: u16,
    pub transfer: u16,
}

const PQ: u16 = 16;
const HLG: u16 = 18;
/// Brightness of white paper in an HDR picture, in candela per square metre (ITU-R BT.2408).
const PAPER: f32 = 203.0;
/// Up to here colours stay as they are; what is brighter shares the rest.
const KNEE: f32 = 0.8;

pub fn of(primaries: u16, transfer: u16) -> Option<Hdr> {
    matches!(transfer, PQ | HLG).then_some(Hdr { primaries, transfer })
}

/// Light for a stored number, where 1 is white paper.
fn pq(v: f32) -> f32 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 32.0);
    let (c1, c2, c3) = (3424.0 / 4096.0, 2413.0 / 128.0, 2392.0 / 128.0);
    let p = v.powf(1.0 / m2);
    ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1) * 10_000.0 / PAPER
}
/// Light of the scene, from 0 to 1.
fn hlg(v: f32) -> f32 {
    let (a, b, c) = (0.178_832_77, 0.284_668_92, 0.559_910_7);
    if v <= 0.5 {
        v * v / 3.0
    } else {
        (((v - c) / a).exp() + b) / 12.0
    }
}

/// To the primaries of sRGB, for linear light.
fn matrix(primaries: u16) -> [[f32; 3]; 3] {
    match primaries {
        9 => [
            [1.660_491, -0.587_641, -0.072_85],
            [-0.124_55, 1.1329, -0.008_349],
            [-0.018_151, -0.100_579, 1.118_73],
        ],
        11 | 12 => [
            [1.224_94, -0.224_94, 0.0],
            [-0.042_057, 1.042_057, 0.0],
            [-0.019_638, -0.078_636, 1.098_274],
        ],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// Changes an HDR picture to ordinary screen colours: highlights are pressed together instead of cut off.
pub fn to_screen(pic: &mut Picture) -> Result<()> {
    let Some(h) = pic.hdr.take() else { return Ok(()) };
    let read: Vec<f32> = (0..=u16::MAX)
        .map(|v| v as f32 / u16::MAX as f32)
        .map(if h.transfer == HLG { hlg } else { pq })
        .collect();
    let m = matrix(h.primaries);
    let write = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let s = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s * u16::MAX as f32).round() as u16
    };
    pic.map(|i| {
        crate::decode::check_budget(i.width(), i.height(), 8, 2)?;
        let mut i = i.to_rgba16();
        for p in i.pixels_mut() {
            let mut c = [0, 1, 2].map(|n| read[p[n] as usize]);
            if h.transfer == HLG {
                // The light of the scene becomes that of a screen with 1000 cd/m².
                let y = 0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2];
                c = c.map(|v| v * y.powf(0.2) * 1000.0 / PAPER);
            }
            let c = m.map(|r| (r[0] * c[0] + r[1] * c[1] + r[2] * c[2]).max(0.0));
            // All three change together, so a bright colour keeps its hue.
            let top = c[0].max(c[1]).max(c[2]);
            let over = (top - KNEE) / (1.0 - KNEE);
            let k = if over > 0.0 {
                (KNEE + (1.0 - KNEE) * over / (1.0 + over)) / top
            } else {
                1.0
            };
            for n in 0..3 {
                p[n] = write(c[n] * k);
            }
        }
        Ok(DynamicImage::ImageRgba16(i))
    })?;
    pic.warn("hdr-tone-mapped", "");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_paper_stays_nearly_white_and_highlights_stay_apart() {
        // 203 candela per square metre are 58 % in PQ and 75 % in HLG.
        assert!((pq(0.5807) - 1.0).abs() < 0.01, "{}", pq(0.5807));
        assert!((hlg(0.75).powf(1.2) * 1000.0 / PAPER - 1.0).abs() < 0.01);
        let shown = |transfer: u16, v: f32| {
            let mut p = crate::empty("png");
            let v = (v * 65535.0) as u16;
            p.frames.push(crate::Frame {
                image: DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(1, 1, image::Rgba([v, v, v, 65535]))),
                delay_ms: 0,
            });
            p.hdr = of(9, transfer);
            to_screen(&mut p).unwrap();
            assert!(p.hdr.is_none() && p.warnings[0].code == "hdr-tone-mapped");
            p.image().to_rgba8().get_pixel(0, 0)[0]
        };
        for (transfer, paper) in [(PQ, 0.5807), (HLG, 0.75)] {
            let (white, bright, most) = (
                shown(transfer, paper),
                shown(transfer, paper + 0.05),
                shown(transfer, 1.0),
            );
            assert!((235..=250).contains(&white), "{white}");
            assert!(white < bright && bright < most, "{white} {bright} {most}");
            assert_eq!(shown(transfer, 0.0), 0);
        }
    }
}
