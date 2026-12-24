//! Draws a QR code or barcode for the page, and writes it where the person chose.
use ff_convert::devtools::codes::{generate_code, Symbology};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::path::Path;

/// Pixels for one module of the picture.
const SCALE: u32 = 8;

/// The picture is made the same way for the screen and for the file, so the two can't differ.
pub fn run(params: &Value, out: Option<&Path>) -> Result<Value> {
    let symbology: Symbology =
        serde_json::from_value(params["symbology"].clone()).map_err(|_| FfError::invalid("choose a kind of code"))?;
    let text = params["payload"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| FfError::invalid("there is nothing to put in the code"))?;
    let code = generate_code(symbology, text, SCALE)?;
    if let Some(dest) = out {
        let bytes = match params["format"].as_str() {
            Some("svg") => code.svg.as_bytes(),
            Some("png") => &code.png,
            _ => return Err(FfError::invalid("save the code as SVG or PNG")),
        };
        std::fs::write(dest, bytes)?;
    }
    Ok(json!({ "svg": code.svg }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_convert::devtools::codes::decode_image;

    #[test]
    fn a_saved_code_reads_back_as_the_text_and_matches_the_picture_shown() {
        let dir = tempfile::tempdir().unwrap();
        let card = "BEGIN:VCARD\nVERSION:3.0\nFN:Sam বাংলা\nEND:VCARD";
        for (kind, text) in [
            ("qr", "https://example.com/a?b=1"),
            ("qr", "WIFI:T:WPA;S:Net\\;1;P:pa\\:ss;H:false;;"),
            ("qr", card),
            ("ean13", "4006381333931"),
            ("code128", "AB-12 xyz"),
        ] {
            let ask = |format: &str| json!({ "symbology": kind, "payload": text, "format": format });
            let png = dir.path().join("code.png");
            let shown = run(&ask("png"), Some(&png)).unwrap();
            let read = decode_image(&image::open(&png).unwrap()).unwrap();
            assert_eq!(read.first().map(|c| c.payload.as_str()), Some(text), "{kind}");
            let svg = dir.path().join("code.svg");
            run(&ask("svg"), Some(&svg)).unwrap();
            assert_eq!(std::fs::read_to_string(svg).unwrap(), shown["svg"].as_str().unwrap());
            assert_eq!(run(&ask("png"), None).unwrap(), shown);
        }
    }

    #[test]
    fn refuses_what_no_code_can_hold() {
        let long = "x".repeat(81);
        for (kind, text) in [
            ("qr", ""),
            ("ean13", "4006381333932"),
            ("code128", long.as_str()),
            ("other", "a"),
        ] {
            assert!(
                run(&json!({ "symbology": kind, "payload": text }), None).is_err(),
                "{kind}"
            );
        }
    }
}
