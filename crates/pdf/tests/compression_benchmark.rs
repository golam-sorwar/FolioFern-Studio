//! Optional, local-only comparison with an installed Ghostscript.
//! Run: cargo test -p ff-pdf --test compression_benchmark -- --ignored --nocapture
//! No benchmark tool or additional codec is bundled with the application.
use ff_core::{Area, Preset};
use ff_pdf::{compress, draw, pages, Doc, Pdfium};
use std::{fs, process::Command, time::Instant};

fn mixed_page() -> Vec<u8> {
    let mut doc = Doc::blank();
    let page = pages::blank_page(&mut doc, 612., 792., None).unwrap();
    doc.set_pages(&[page]).unwrap();
    let img = image::RgbImage::from_fn(1600, 1200, |x, y| {
        // Smooth light falloff, textured blocks and deterministic sensor-like noise.
        let noise = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(2246822519)).rotate_left((x + y) % 23) % 17;
        image::Rgb([
            (x * 230 / 1600 + noise) as u8,
            (y * 230 / 1200 + noise) as u8,
            ((x / 32 + y / 32) % 3 * 65 + noise) as u8,
        ])
    });
    let mut bytes = Vec::new();
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 96))
        .unwrap();
    draw::add_image(
        &mut doc,
        0,
        &Area {
            x: 48.,
            y: 100.,
            w: 512.,
            h: 384.,
        },
        &bytes,
        1.,
    )
    .unwrap();
    draw::add_text(
        &mut doc,
        0,
        &Area {
            x: 48.,
            y: 530.,
            w: 500.,
            h: 40.,
        },
        "Readable text 0123456789",
        12.,
        "#000000",
        false,
    )
    .unwrap();
    doc.save().unwrap()
}

#[test]
#[ignore = "uses locally installed Ghostscript for comparison"]
fn compare_mixed_page() {
    let src = mixed_page();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    fs::write(path.join("input.pdf"), &src).unwrap();
    let lib = Pdfium::get().unwrap();
    let original = lib.open(src.clone(), None).unwrap();
    let text = original.text(0).unwrap().plain();
    assert!(text.contains("Readable text"));
    let reference = original.render(0, 144.).unwrap();
    let target = 100_000;
    println!("source={} bytes, target={} bytes", src.len(), target);
    for engine in ["Ghostscript ebook", "FolioFern screen", "FolioFern target"] {
        let start = Instant::now();
        let data = if engine == "Ghostscript ebook" {
            let status = Command::new("gs")
                .current_dir(path)
                .args([
                    "-q",
                    "-dSAFER",
                    "-dBATCH",
                    "-dNOPAUSE",
                    "-sDEVICE=pdfwrite",
                    "-dPDFSETTINGS=/ebook",
                    "-sOutputFile=ebook.pdf",
                    "input.pdf",
                ])
                .status()
                .unwrap();
            assert!(status.success());
            fs::read(path.join("ebook.pdf")).unwrap()
        } else {
            let limit = (engine == "FolioFern target").then_some(target);
            let (data, _) = compress::compress(&src, Preset::Screen, limit, None, None, &|| false).unwrap();
            if let Some(max) = limit {
                assert!(data.len() as u64 <= max);
            }
            data
        };
        let elapsed = start.elapsed();
        let size = data.len();
        let reopened = lib.open(data, None).unwrap();
        assert_eq!(reopened.pages, 1);
        assert_eq!(reopened.text(0).unwrap().plain(), text);
        let result = reopened.render(0, 144.).unwrap();
        assert_eq!(result.dimensions(), reference.dimensions());
        // Evaluate just the picture region, excluding the white paper and text.
        let mut squared = 0.;
        for y in 200..968 {
            for x in 96..1120 {
                for c in 0..3 {
                    squared += f64::from(reference[(x, y)][c].abs_diff(result[(x, y)][c])).powi(2);
                }
            }
        }
        let mse = squared / (1024. * 768. * 3.);
        let psnr = 10. * (255. * 255. / mse).log10();
        println!(
            "{engine}: {size} bytes, {:.2}% reduction, {psnr:.2} dB RGB, {elapsed:?}, text matched",
            100. - size as f64 * 100. / src.len() as f64
        );
        assert!(psnr > 25., "failed image quality threshold for {engine}");
    }
    assert_eq!(fs::read(path.join("input.pdf")).unwrap(), src);
}
