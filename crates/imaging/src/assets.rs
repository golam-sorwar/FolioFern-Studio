//! Visual asset generation: icon packs, responsive web/photo bundles, and reusable profiles.
use crate::{
    codec::{self, Settings},
    decode, geometry, metadata, Frame, Picture,
};
use ff_core::{FfError, Filter, ImageFormat, MetadataPolicy, Result, Warning};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    io::Cursor,
};

pub const ASSET_BUNDLE_VERSION: u32 = 1;
pub const ASSET_PROFILE_VERSION: u32 = 1;
pub const ASSET_MANIFEST_VERSION: u32 = 1;

const ICON_MAX_EDGE: u32 = 1024;
const OG_WIDTH: u32 = 1200;
const OG_HEIGHT: u32 = 630;
const PRINT_4X6_WIDTH: u32 = 1800;
const PRINT_4X6_HEIGHT: u32 = 1200;
const PRINT_4X6_DPI: f32 = 300.0;
const THUMBNAIL_MAX_EDGE: u32 = 320;

const ICO_SIZES: &[u32] = &[16, 32, 48];
const ICNS_CHUNKS: &[([u8; 4], u32)] = &[
    (*b"ic11", 32),
    (*b"ic12", 64),
    (*b"ic07", 128),
    (*b"ic08", 256),
    (*b"ic13", 256),
    (*b"ic09", 512),
    (*b"ic14", 512),
    (*b"ic10", 1024),
];
const IOS_SIZES: &[u32] = &[20, 29, 40, 58, 60, 76, 80, 87, 120, 152, 167, 180, 1024];
const ANDROID_DENSITIES: &[(&str, u32, u32)] = &[
    ("mdpi", 48, 108),
    ("hdpi", 72, 162),
    ("xhdpi", 96, 216),
    ("xxhdpi", 144, 324),
    ("xxxhdpi", 192, 432),
];

/// Mask applied to generated icon frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MaskShape {
    #[default]
    Square,
    Rounded,
    Circle,
}

/// Settings for generating a multi-platform icon pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconPackOptions {
    pub app_name: String,
    pub padding_percent: f32,
    pub background_hex: Option<String>,
    pub mask_shape: MaskShape,
    pub include_favicon: bool,
    pub include_ico: bool,
    pub include_icns: bool,
    pub include_ios: bool,
    pub include_android: bool,
    pub include_pwa: bool,
    pub adaptive_foreground_bytes: Option<Vec<u8>>,
    pub adaptive_background_hex: Option<String>,
}

impl Default for IconPackOptions {
    fn default() -> Self {
        Self {
            app_name: "App".into(),
            padding_percent: 0.0,
            background_hex: None,
            mask_shape: MaskShape::Square,
            include_favicon: true,
            include_ico: true,
            include_icns: true,
            include_ios: true,
            include_android: true,
            include_pwa: true,
            adaptive_foreground_bytes: None,
            adaptive_background_hex: None,
        }
    }
}

/// One generated binary asset inside a bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedAsset {
    pub relative_path: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// A variant that could not be produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedVariant {
    pub relative_path: String,
    pub reason: String,
}

/// Output of icon pack, web bundle, or profile generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetBundle {
    pub version: u32,
    pub assets: Vec<GeneratedAsset>,
    pub text_files: Vec<(String, String)>,
    pub warnings: Vec<Warning>,
    pub failed: Vec<FailedVariant>,
}

/// Settings for generating responsive web and photo derivatives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebBundleOptions {
    pub stem: String,
    pub widths: Vec<u32>,
    pub densities: Vec<u8>,
    pub formats: Vec<ImageFormat>,
    pub quality: u8,
    pub include_thumbnail: bool,
    pub include_social_og: bool,
    pub include_print_4x6: bool,
    pub emit_srcset_html: bool,
    pub emit_css_palette: bool,
}

impl Default for WebBundleOptions {
    fn default() -> Self {
        Self {
            stem: "image".into(),
            widths: vec![320, 640, 1280],
            densities: vec![1, 2],
            formats: vec![ImageFormat::Webp, ImageFormat::Jpeg],
            quality: 82,
            include_thumbnail: true,
            include_social_og: false,
            include_print_4x6: false,
            emit_srcset_html: true,
            emit_css_palette: true,
        }
    }
}

/// Reusable multi-output asset profile that can be saved and re-run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetProfile {
    pub version: u32,
    pub name: String,
    pub icon_pack: Option<IconPackOptions>,
    pub web_bundle: Option<WebBundleOptions>,
}

/// Summary entry recorded in an `AssetManifest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub relative_path: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub bytes: usize,
    pub sha256: String,
}

/// Deterministic inventory of a profile run, including any failed variants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetManifest {
    pub version: u32,
    pub profile_name: String,
    pub entries: Vec<ManifestEntry>,
    pub failed: Vec<FailedVariant>,
}

/// Generates a multi-platform icon pack from a raster or SVG source.
pub fn generate_icon_pack(source_bytes: &[u8], options: &IconPackOptions) -> Result<AssetBundle> {
    generate_icon_pack_filtered(source_bytes, options, None)
}

/// Generates responsive web assets, thumbnails, social previews, print crops, CSS palette, and HTML snippet.
pub fn generate_web_bundle(source_bytes: &[u8], options: &WebBundleOptions) -> Result<AssetBundle> {
    generate_web_bundle_filtered(source_bytes, options, None)
}

/// Executes a saved profile and produces both the asset bundle and a manifest.
/// When `only_variants` is `Some`, only the named relative paths are generated.
pub fn run_profile(
    source_bytes: &[u8],
    profile: &AssetProfile,
    only_variants: Option<&[String]>,
) -> Result<(AssetBundle, AssetManifest)> {
    if profile.version == 0 || profile.version > ASSET_PROFILE_VERSION {
        return Err(FfError::invalid(format!(
            "unsupported asset profile version {}",
            profile.version
        )));
    }
    if profile.icon_pack.is_none() && profile.web_bundle.is_none() {
        return Err(FfError::invalid(
            "asset profile must include an icon pack, a web bundle, or both",
        ));
    }

    let filter: Option<HashSet<&str>> = only_variants.map(|items| items.iter().map(String::as_str).collect());
    let mut combined = AssetBundle {
        version: ASSET_BUNDLE_VERSION,
        assets: Vec::new(),
        text_files: Vec::new(),
        warnings: Vec::new(),
        failed: Vec::new(),
    };

    if let Some(icon_opts) = &profile.icon_pack {
        let part = generate_icon_pack_filtered(source_bytes, icon_opts, filter.as_ref())?;
        merge_bundle(&mut combined, part);
    }
    if let Some(web_opts) = &profile.web_bundle {
        let part = generate_web_bundle_filtered(source_bytes, web_opts, filter.as_ref())?;
        merge_bundle(&mut combined, part);
    }

    if let Some(wanted) = &filter {
        let produced: HashSet<&str> = combined
            .assets
            .iter()
            .map(|a| a.relative_path.as_str())
            .chain(combined.text_files.iter().map(|(p, _)| p.as_str()))
            .chain(combined.failed.iter().map(|f| f.relative_path.as_str()))
            .collect();
        for req in wanted {
            if !produced.contains(req) {
                push_warning(
                    &mut combined.warnings,
                    "unknown-variant",
                    format!("requested variant “{req}” is not defined by this profile"),
                );
            }
        }
    }

    let manifest = AssetManifest {
        version: ASSET_MANIFEST_VERSION,
        profile_name: profile.name.clone(),
        entries: combined
            .assets
            .iter()
            .map(|a| ManifestEntry {
                relative_path: a.relative_path.clone(),
                width: a.width,
                height: a.height,
                format: a.format.clone(),
                bytes: a.bytes.len(),
                sha256: a.sha256.clone(),
            })
            .collect(),
        failed: combined.failed.clone(),
    };

    Ok((combined, manifest))
}

/// Independently verifies every asset header/dimensions, SHA-256 digest, and every file reference in
/// `Contents.json`, `manifest.webmanifest`, and `snippet.html`. Returns an empty list when all checks pass.
pub fn verify_bundle(bundle: &AssetBundle) -> Result<Vec<String>> {
    let mut issues = Vec::new();
    let mut asset_map: HashMap<&str, &GeneratedAsset> = HashMap::with_capacity(bundle.assets.len());

    for asset in &bundle.assets {
        if !is_safe_relative_path(&asset.relative_path) {
            issues.push(format!("unsafe relative path: {}", asset.relative_path));
            continue;
        }
        if asset_map.insert(asset.relative_path.as_str(), asset).is_some() {
            issues.push(format!("duplicate asset path: {}", asset.relative_path));
        }
        let actual_hash = sha256_hex(&asset.bytes);
        if actual_hash != asset.sha256 {
            issues.push(format!(
                "{}: sha256 mismatch (declared {}, actual {})",
                asset.relative_path, asset.sha256, actual_hash
            ));
        }
        if asset.bytes.is_empty() {
            issues.push(format!("{}: empty asset payload", asset.relative_path));
            continue;
        }
        verify_asset_bytes(asset, &mut issues);
    }

    for (path, content) in &bundle.text_files {
        if !is_safe_relative_path(path) {
            issues.push(format!("unsafe text file path: {path}"));
            continue;
        }
        let base_dir = parent_dir(path);
        if path == "Contents.json" || path.ends_with("/Contents.json") {
            verify_ios_contents_json(path, base_dir, content, &asset_map, &mut issues);
        } else if path == "manifest.webmanifest" || path.ends_with("/manifest.webmanifest") {
            verify_web_manifest(path, base_dir, content, &asset_map, &mut issues);
        } else if path == "snippet.html" || path.ends_with("/snippet.html") || path.ends_with(".html") {
            verify_html_references(path, base_dir, content, &asset_map, &mut issues);
        }
    }

    Ok(issues)
}

fn generate_icon_pack_filtered(
    source_bytes: &[u8],
    options: &IconPackOptions,
    filter: Option<&HashSet<&str>>,
) -> Result<AssetBundle> {
    if !options.padding_percent.is_finite() || !(0.0..=45.0).contains(&options.padding_percent) {
        return Err(FfError::invalid("padding percent must be between 0 and 45"));
    }
    let bg = options.background_hex.as_deref().map(geometry::colour).transpose()?;
    let adaptive_bg = options
        .adaptive_background_hex
        .as_deref()
        .map(geometry::colour)
        .transpose()?
        .or(bg)
        .unwrap_or([255, 255, 255, 255]);

    let mut pic = decode::decode(source_bytes, Some(ICON_MAX_EDGE))?;
    geometry::orient(&mut pic)?;
    metadata::to_srgb(&mut pic)?;
    let (src_w, src_h) = pic.size();
    if src_w == 0 || src_h == 0 {
        return Err(FfError::damaged("image has zero dimension"));
    }

    let mut warnings = pic.warnings.clone();
    if pic.source_format != "svg" && (src_w < ICON_MAX_EDGE || src_h < ICON_MAX_EDGE) {
        push_warning(
            &mut warnings,
            "low-source-resolution",
            format!("source is {src_w}×{src_h}; at least 1024×1024 is recommended"),
        );
    }
    if src_w != src_h {
        push_warning(
            &mut warnings,
            "non-square-source",
            format!("source is {src_w}×{src_h}; artwork was centred inside a square canvas"),
        );
    }
    if !pic.has_alpha() && bg.is_none() {
        push_warning(
            &mut warnings,
            "no-source-transparency",
            "source image has no transparency; icons fill the full canvas",
        );
    }

    let adaptive_fg_pic = if options.include_android {
        if let Some(fg_bytes) = &options.adaptive_foreground_bytes {
            let mut fg = decode::decode(fg_bytes, Some(432))?;
            geometry::orient(&mut fg)?;
            metadata::to_srgb(&mut fg)?;
            Some(fg)
        } else {
            push_warning(
                &mut warnings,
                "adaptive-layers-synthesized",
                "separate Android adaptive foreground was not supplied; synthesized from the main artwork",
            );
            None
        }
    } else {
        None
    };

    let mut assets = Vec::new();
    let mut text_files = Vec::new();
    let mut failed = Vec::new();
    let mut png_cache: HashMap<u32, Vec<u8>> = HashMap::new();
    let src_img = pic.image();

    // Helper caches standard masked/padded PNG encodings by pixel size.
    let mut standard_png = |size: u32| -> Result<Vec<u8>> {
        if let Some(cached) = png_cache.get(&size) {
            return Ok(cached.clone());
        }
        let rgba = render_icon_canvas(src_img, size, options.padding_percent, bg, options.mask_shape)?;
        let encoded = encode_rgba_png(&rgba)?;
        png_cache.insert(size, encoded.clone());
        Ok(encoded)
    };

    if options.include_favicon {
        for &size in &[16u32, 32] {
            let path = format!("favicon-{size}x{size}.png");
            if want_path(&path, filter) {
                match standard_png(size) {
                    Ok(bytes) => assets.push(make_asset(path, size, size, "png", bytes)),
                    Err(e) => failed.push(FailedVariant {
                        relative_path: path,
                        reason: e.to_string(),
                    }),
                }
            }
        }
    }

    if (options.include_ico || options.include_favicon) && want_path("favicon.ico", filter) {
        let mut entries = Vec::with_capacity(ICO_SIZES.len());
        let mut ico_err = None;
        for &size in ICO_SIZES {
            match standard_png(size) {
                Ok(bytes) => entries.push((size, bytes)),
                Err(e) => {
                    ico_err = Some(e);
                    break;
                }
            }
        }
        match ico_err {
            Some(e) => failed.push(FailedVariant {
                relative_path: "favicon.ico".into(),
                reason: e.to_string(),
            }),
            None => match build_ico(&entries) {
                Ok(bytes) => assets.push(make_asset("favicon.ico".into(), 48, 48, "ico", bytes)),
                Err(e) => failed.push(FailedVariant {
                    relative_path: "favicon.ico".into(),
                    reason: e.to_string(),
                }),
            },
        }
    }

    if options.include_icns && want_path("AppIcon.icns", filter) {
        let mut chunks = Vec::with_capacity(ICNS_CHUNKS.len());
        let mut icns_err = None;
        for &(tag, size) in ICNS_CHUNKS {
            match standard_png(size) {
                Ok(bytes) => chunks.push((tag, bytes)),
                Err(e) => {
                    icns_err = Some(e);
                    break;
                }
            }
        }
        match icns_err {
            Some(e) => failed.push(FailedVariant {
                relative_path: "AppIcon.icns".into(),
                reason: e.to_string(),
            }),
            None => match build_icns(&chunks) {
                Ok(bytes) => assets.push(make_asset("AppIcon.icns".into(), 1024, 1024, "icns", bytes)),
                Err(e) => failed.push(FailedVariant {
                    relative_path: "AppIcon.icns".into(),
                    reason: e.to_string(),
                }),
            },
        }
    }

    if options.include_ios {
        let mut ios_generated = HashSet::new();
        for &size in IOS_SIZES {
            let path = format!("AppIcon.appiconset/icon-{size}.png");
            if want_path(&path, filter) {
                match standard_png(size) {
                    Ok(bytes) => {
                        ios_generated.insert(size);
                        assets.push(make_asset(path, size, size, "png", bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: path,
                        reason: e.to_string(),
                    }),
                }
            }
        }
        let contents_path = "AppIcon.appiconset/Contents.json";
        if !ios_generated.is_empty() && want_text_file(contents_path, filter) {
            text_files.push((contents_path.into(), build_ios_contents_json(&ios_generated)));
        }
    }

    if options.include_android {
        let mut any_android = false;
        let (fg_img, fg_padding) = match &adaptive_fg_pic {
            Some(fg) => (fg.image(), options.padding_percent),
            // Keep synthesized foreground artwork within Android's 66dp safe zone on a 108dp layer.
            None => (src_img, options.padding_percent.max(18.0)),
        };

        for &(density, launcher_px, adaptive_px) in ANDROID_DENSITIES {
            let launcher_path = format!("android/mipmap-{density}/ic_launcher.png");
            if want_path(&launcher_path, filter) {
                match standard_png(launcher_px) {
                    Ok(bytes) => {
                        any_android = true;
                        assets.push(make_asset(launcher_path, launcher_px, launcher_px, "png", bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: launcher_path,
                        reason: e.to_string(),
                    }),
                }
            }

            let fg_path = format!("android/mipmap-{density}/ic_launcher_foreground.png");
            if want_path(&fg_path, filter) {
                match render_icon_canvas(fg_img, adaptive_px, fg_padding, None, MaskShape::Square)
                    .and_then(|img| encode_rgba_png(&img))
                {
                    Ok(bytes) => {
                        any_android = true;
                        assets.push(make_asset(fg_path, adaptive_px, adaptive_px, "png", bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: fg_path,
                        reason: e.to_string(),
                    }),
                }
            }

            let bg_path = format!("android/mipmap-{density}/ic_launcher_background.png");
            if want_path(&bg_path, filter) {
                let bg_img = RgbaImage::from_pixel(adaptive_px, adaptive_px, Rgba(adaptive_bg));
                match encode_rgba_png(&bg_img) {
                    Ok(bytes) => {
                        any_android = true;
                        assets.push(make_asset(bg_path, adaptive_px, adaptive_px, "png", bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: bg_path,
                        reason: e.to_string(),
                    }),
                }
            }
        }

        let xml_path = "android/mipmap-anydpi-v26/ic_launcher.xml";
        if any_android && want_text_file(xml_path, filter) {
            text_files.push((xml_path.into(), build_android_adaptive_xml()));
        }
    }

    if options.include_pwa {
        let mut pwa_icons: Vec<(&str, u32, &str)> = Vec::new();
        for &(filename, size) in &[("icon-192.png", 192u32), ("icon-512.png", 512u32)] {
            let path = format!("pwa/{filename}");
            if want_path(&path, filter) {
                match standard_png(size) {
                    Ok(bytes) => {
                        pwa_icons.push((filename, size, "any"));
                        assets.push(make_asset(path, size, size, "png", bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: path,
                        reason: e.to_string(),
                    }),
                }
            }
        }

        let maskable_path = "pwa/icon-512-maskable.png";
        if want_path(maskable_path, filter) {
            let maskable_bg = bg.unwrap_or([255, 255, 255, 255]);
            let maskable_pad = options.padding_percent.max(10.0);
            match render_icon_canvas(src_img, 512, maskable_pad, Some(maskable_bg), MaskShape::Square)
                .and_then(|img| encode_rgba_png(&img))
            {
                Ok(bytes) => {
                    pwa_icons.push(("icon-512-maskable.png", 512, "maskable"));
                    assets.push(make_asset(maskable_path.into(), 512, 512, "png", bytes));
                }
                Err(e) => failed.push(FailedVariant {
                    relative_path: maskable_path.into(),
                    reason: e.to_string(),
                }),
            }
        }

        let manifest_path = "pwa/manifest.webmanifest";
        if !pwa_icons.is_empty() && want_text_file(manifest_path, filter) {
            let app_name = options.app_name.trim();
            let app_name = if app_name.is_empty() { "App" } else { app_name };
            let theme = hex_rgb(bg.unwrap_or([255, 255, 255, 255]));
            text_files.push((manifest_path.into(), build_pwa_manifest(app_name, &theme, &pwa_icons)));
        }
    }

    Ok(AssetBundle {
        version: ASSET_BUNDLE_VERSION,
        assets,
        text_files,
        warnings,
        failed,
    })
}

fn generate_web_bundle_filtered(
    source_bytes: &[u8],
    options: &WebBundleOptions,
    filter: Option<&HashSet<&str>>,
) -> Result<AssetBundle> {
    if !(1..=100).contains(&options.quality) {
        return Err(FfError::invalid("quality must be between 1 and 100"));
    }
    if options.formats.is_empty() {
        return Err(FfError::invalid("at least one output format is required"));
    }
    for &w in &options.widths {
        if w == 0 || w > 65_500 {
            return Err(FfError::invalid("widths must be between 1 and 65500 pixels"));
        }
    }
    for &d in &options.densities {
        if d == 0 || d > 4 {
            return Err(FfError::invalid("densities must be between 1 and 4"));
        }
    }

    let stem = sanitize_stem(&options.stem);
    let mut pic = decode::decode(source_bytes, Some(2048))?;
    geometry::orient(&mut pic)?;
    metadata::to_srgb(&mut pic)?;
    let (src_w, src_h) = pic.size();
    if src_w == 0 || src_h == 0 {
        return Err(FfError::damaged("image has zero dimension"));
    }

    let mut widths = options.widths.clone();
    widths.sort_unstable();
    widths.dedup();
    let mut densities = options.densities.clone();
    densities.sort_unstable();
    densities.dedup();
    if densities.is_empty() {
        densities.push(1);
    }

    let mut formats = Vec::with_capacity(options.formats.len());
    for &f in &options.formats {
        if !formats.contains(&f) {
            formats.push(f);
        }
    }

    let settings = Settings {
        quality: options.quality,
        lossless: false,
        progressive: true,
        full_chroma: options.quality >= codec::FULL_CHROMA,
        background: [255, 255, 255, 255],
    };

    let mut warnings = pic.warnings.clone();
    let mut assets = Vec::new();
    let mut text_files = Vec::new();
    let mut failed = Vec::new();
    let mut responsive_by_format: BTreeMap<usize, Vec<ResponsiveVariant>> = BTreeMap::new();
    let mut scaled_cache: HashMap<(u32, u32), DynamicImage> = HashMap::new();
    let src_img = pic.image();

    let mut upscaled_any = false;
    for &w in &widths {
        for &d in &densities {
            let target_w = w.saturating_mul(d as u32);
            if target_w == 0 || target_w > 65_500 {
                continue;
            }
            let target_h = ((src_h as f64 * target_w as f64 / src_w as f64).round() as u32).clamp(1, 65_500);

            for (fmt_idx, &fmt) in formats.iter().enumerate() {
                let path = if d == 1 {
                    format!("{stem}-{w}w.{}", fmt.ext())
                } else {
                    format!("{stem}-{w}w-{d}x.{}", fmt.ext())
                };
                if !want_path(&path, filter) {
                    continue;
                }
                if target_w > src_w || target_h > src_h {
                    upscaled_any = true;
                }
                let scaled = match scaled_cache.get(&(target_w, target_h)) {
                    Some(img) => img.clone(),
                    None => match geometry::scale(src_img, (0, 0, src_w, src_h), target_w, target_h, Filter::Lanczos) {
                        Ok(img) => {
                            scaled_cache.insert((target_w, target_h), img.clone());
                            img
                        }
                        Err(e) => {
                            failed.push(FailedVariant {
                                relative_path: path,
                                reason: e.to_string(),
                            });
                            continue;
                        }
                    },
                };

                match encode_variant(&scaled, fmt, &settings, None) {
                    Ok(bytes) => {
                        responsive_by_format
                            .entry(fmt_idx)
                            .or_default()
                            .push(ResponsiveVariant {
                                width: target_w,
                                height: target_h,
                                path: path.clone(),
                                density: d,
                            });
                        assets.push(make_asset(path, target_w, target_h, fmt.ext(), bytes));
                    }
                    Err(e) => failed.push(FailedVariant {
                        relative_path: path,
                        reason: e.to_string(),
                    }),
                }
            }
        }
    }

    if upscaled_any {
        push_warning(
            &mut warnings,
            "upscaled-variant",
            format!("one or more requested widths exceed the source size ({src_w}×{src_h})"),
        );
    }

    if options.include_thumbnail {
        let thumb_fmt = pick_thumbnail_format(&formats);
        let path = format!("{stem}-thumb.{}", thumb_fmt.ext());
        if want_path(&path, filter) {
            let scale_k = (THUMBNAIL_MAX_EDGE as f64 / src_w.max(src_h) as f64).min(1.0);
            let tw = ((src_w as f64 * scale_k).round() as u32).max(1);
            let th = ((src_h as f64 * scale_k).round() as u32).max(1);
            match geometry::scale(src_img, (0, 0, src_w, src_h), tw, th, Filter::Lanczos)
                .and_then(|img| encode_variant(&img, thumb_fmt, &settings, None))
            {
                Ok(bytes) => assets.push(make_asset(path, tw, th, thumb_fmt.ext(), bytes)),
                Err(e) => failed.push(FailedVariant {
                    relative_path: path,
                    reason: e.to_string(),
                }),
            }
        }
    }

    if options.include_social_og {
        let path = format!("{stem}-og.jpg");
        if want_path(&path, filter) {
            match scale_cover(src_img, OG_WIDTH, OG_HEIGHT)
                .and_then(|img| encode_variant(&img, ImageFormat::Jpeg, &settings, None))
            {
                Ok(bytes) => assets.push(make_asset(path, OG_WIDTH, OG_HEIGHT, "jpg", bytes)),
                Err(e) => failed.push(FailedVariant {
                    relative_path: path,
                    reason: e.to_string(),
                }),
            }
        }
    }

    if options.include_print_4x6 {
        let path = format!("{stem}-print-4x6.jpg");
        if want_path(&path, filter) {
            let print_settings = Settings {
                quality: options.quality.max(92),
                lossless: false,
                progressive: false,
                full_chroma: true,
                background: [255, 255, 255, 255],
            };
            match scale_cover(src_img, PRINT_4X6_WIDTH, PRINT_4X6_HEIGHT)
                .and_then(|img| encode_variant(&img, ImageFormat::Jpeg, &print_settings, Some(PRINT_4X6_DPI)))
            {
                Ok(bytes) => assets.push(make_asset(path, PRINT_4X6_WIDTH, PRINT_4X6_HEIGHT, "jpg", bytes)),
                Err(e) => failed.push(FailedVariant {
                    relative_path: path,
                    reason: e.to_string(),
                }),
            }
        }
    }

    if options.emit_css_palette && want_text_file("palette.css", filter) {
        let palette = extract_palette(src_img, 5);
        text_files.push(("palette.css".into(), build_palette_css(&palette)));
    }

    if let Some(html) = (options.emit_srcset_html && want_text_file("snippet.html", filter))
        .then(|| build_srcset_html(&formats, &responsive_by_format, &assets))
        .flatten()
    {
        text_files.push(("snippet.html".into(), html));
    }

    Ok(AssetBundle {
        version: ASSET_BUNDLE_VERSION,
        assets,
        text_files,
        warnings,
        failed,
    })
}

struct ResponsiveVariant {
    width: u32,
    height: u32,
    path: String,
    density: u8,
}

#[derive(Default)]
struct ColourBucket {
    count: u64,
    r: u64,
    g: u64,
    b: u64,
}

fn want_path(path: &str, filter: Option<&HashSet<&str>>) -> bool {
    filter.is_none_or(|set| set.contains(path))
}

fn want_text_file(path: &str, filter: Option<&HashSet<&str>>) -> bool {
    filter.is_none_or(|set| set.contains(path))
}

fn merge_bundle(dst: &mut AssetBundle, src: AssetBundle) {
    dst.assets.extend(src.assets);
    dst.text_files.extend(src.text_files);
    for w in src.warnings {
        push_warning(&mut dst.warnings, &w.code, w.detail);
    }
    dst.failed.extend(src.failed);
}

fn push_warning(warnings: &mut Vec<Warning>, code: &str, detail: impl Into<String>) {
    let detail = detail.into();
    if !warnings.iter().any(|w| w.code == code && w.detail == detail) {
        warnings.push(Warning::new(code, detail));
    }
}

fn make_asset(relative_path: String, width: u32, height: u32, format: &str, bytes: Vec<u8>) -> GeneratedAsset {
    let sha256 = sha256_hex(&bytes);
    GeneratedAsset {
        relative_path,
        width,
        height,
        format: format.into(),
        bytes,
        sha256,
    }
}

fn sanitize_stem(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if (ch.is_whitespace() || ch == '.') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "image".into()
    } else {
        trimmed
    }
}

fn render_icon_canvas(
    img: &DynamicImage,
    size: u32,
    padding_percent: f32,
    bg: Option<[u8; 4]>,
    mask: MaskShape,
) -> Result<RgbaImage> {
    decode::check_budget(size, size, 4, 2)?;
    let (iw, ih) = (img.width(), img.height());
    if iw == 0 || ih == 0 || size == 0 {
        return Err(FfError::invalid("icon dimensions must be positive"));
    }

    let pad = ((size as f64) * (padding_percent as f64 / 100.0)).round() as u32;
    let inner = size.saturating_sub(pad.saturating_mul(2)).max(1);
    let k = (inner as f64 / iw as f64).min(inner as f64 / ih as f64);
    let tw = ((iw as f64 * k).round() as u32).clamp(1, inner);
    let th = ((ih as f64 * k).round() as u32).clamp(1, inner);

    let scaled = geometry::scale(img, (0, 0, iw, ih), tw, th, Filter::Lanczos)?.to_rgba8();
    let ox = (size - tw) / 2;
    let oy = (size - th) / 2;

    let mut canvas = RgbaImage::from_pixel(size, size, Rgba(bg.unwrap_or([0, 0, 0, 0])));
    for y in 0..th {
        for x in 0..tw {
            let src = scaled.get_pixel(x, y).0;
            let dst_px = canvas.get_pixel_mut(ox + x, oy + y);
            let dst = dst_px.0;
            if dst[3] == 0 {
                *dst_px = Rgba(src);
            } else {
                *dst_px = Rgba(blend_over(src, dst));
            }
        }
    }

    if mask != MaskShape::Square {
        apply_mask(&mut canvas, mask);
    }

    Ok(canvas)
}

fn blend_over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mix = |s: u8, d: u8| -> u8 {
        let num = (s as f32 / 255.0) * sa + (d as f32 / 255.0) * da * (1.0 - sa);
        ((num / out_a) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn apply_mask(img: &mut RgbaImage, mask: MaskShape) {
    let size = img.width() as f64;
    let half = size * 0.5;
    let corner_r = size * 0.2237;

    for (x, y, px) in img.enumerate_pixels_mut() {
        let dx = (x as f64 + 0.5 - half).abs();
        let dy = (y as f64 + 0.5 - half).abs();
        let signed_dist = match mask {
            MaskShape::Square => -1.0,
            MaskShape::Circle => (dx * dx + dy * dy).sqrt() - half,
            MaskShape::Rounded => {
                let qx = dx - (half - corner_r);
                let qy = dy - (half - corner_r);
                let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let in_d = qx.max(qy).min(0.0);
                out_d + in_d - corner_r
            }
        };
        let coverage = (0.5 - signed_dist).clamp(0.0, 1.0);
        if coverage < 1.0 {
            px.0[3] = ((px.0[3] as f64) * coverage).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn encode_rgba_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
    .map_err(|e| FfError::damaged(format!("png encoder: {e}")))?;
    Ok(out)
}

fn build_ico(entries: &[(u32, Vec<u8>)]) -> Result<Vec<u8>> {
    let count = u16::try_from(entries.len()).map_err(|_| FfError::invalid("too many ICO entries"))?;
    let header_len = 6usize
        .checked_add(
            entries
                .len()
                .checked_mul(16)
                .ok_or_else(|| FfError::invalid("ICO overflow"))?,
        )
        .ok_or_else(|| FfError::invalid("ICO overflow"))?;
    let total_payload: usize = entries.iter().try_fold(0usize, |acc, (_, b)| {
        acc.checked_add(b.len())
            .ok_or_else(|| FfError::invalid("ICO too large"))
    })?;
    let mut out = Vec::with_capacity(header_len.saturating_add(total_payload));

    // ICONDIR: reserved (0), type (1 = ICO), count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = header_len;
    for &(size, ref png) in entries {
        if size == 0 || size > 256 {
            return Err(FfError::invalid("ICO entries must be 1 to 256 pixels"));
        }
        let dim = if size == 256 { 0u8 } else { size as u8 };
        let byte_len = u32::try_from(png.len()).map_err(|_| FfError::invalid("ICO entry too large"))?;
        let off_u32 = u32::try_from(offset).map_err(|_| FfError::invalid("ICO offset overflow"))?;
        // ICONDIRENTRY (16 bytes).
        out.push(dim);
        out.push(dim);
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&byte_len.to_le_bytes());
        out.extend_from_slice(&off_u32.to_le_bytes());
        offset = offset
            .checked_add(png.len())
            .ok_or_else(|| FfError::invalid("ICO offset overflow"))?;
    }

    for (_, png) in entries {
        out.extend_from_slice(png);
    }

    Ok(out)
}

fn build_icns(chunks: &[([u8; 4], Vec<u8>)]) -> Result<Vec<u8>> {
    let mut total_len = 8usize;
    for (_, data) in chunks {
        let chunk_len = 8usize
            .checked_add(data.len())
            .ok_or_else(|| FfError::invalid("ICNS chunk overflow"))?;
        total_len = total_len
            .checked_add(chunk_len)
            .ok_or_else(|| FfError::invalid("ICNS file overflow"))?;
    }
    let total_u32 = u32::try_from(total_len).map_err(|_| FfError::invalid("ICNS file exceeds 4 GiB"))?;

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&total_u32.to_be_bytes());
    for (tag, data) in chunks {
        let chunk_len = u32::try_from(8 + data.len()).map_err(|_| FfError::invalid("ICNS chunk too large"))?;
        out.extend_from_slice(tag);
        out.extend_from_slice(&chunk_len.to_be_bytes());
        out.extend_from_slice(data);
    }

    Ok(out)
}

fn build_ios_contents_json(generated: &HashSet<u32>) -> String {
    let specs: &[(&str, &str, &str, u32)] = &[
        ("iphone", "20x20", "2x", 40),
        ("iphone", "20x20", "3x", 60),
        ("iphone", "29x29", "2x", 58),
        ("iphone", "29x29", "3x", 87),
        ("iphone", "40x40", "2x", 80),
        ("iphone", "40x40", "3x", 120),
        ("iphone", "60x60", "2x", 120),
        ("iphone", "60x60", "3x", 180),
        ("ipad", "20x20", "1x", 20),
        ("ipad", "20x20", "2x", 40),
        ("ipad", "29x29", "1x", 29),
        ("ipad", "29x29", "2x", 58),
        ("ipad", "40x40", "1x", 40),
        ("ipad", "40x40", "2x", 80),
        ("ipad", "76x76", "1x", 76),
        ("ipad", "76x76", "2x", 152),
        ("ipad", "83.5x83.5", "2x", 167),
        ("ios-marketing", "1024x1024", "1x", 1024),
    ];

    let images: Vec<serde_json::Value> = specs
        .iter()
        .filter(|(_, _, _, px)| generated.contains(px))
        .map(|(idiom, size, scale, px)| {
            serde_json::json!({
                "filename": format!("icon-{px}.png"),
                "idiom": idiom,
                "scale": scale,
                "size": size,
            })
        })
        .collect();

    let doc = serde_json::json!({
        "images": images,
        "info": {
            "version": 1
        }
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{\"images\":[],\"info\":{\"version\":1}}".into())
}

fn build_android_adaptive_xml() -> String {
    concat!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
        "<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n",
        "    <background android:drawable=\"@mipmap/ic_launcher_background\" />\n",
        "    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\" />\n",
        "</adaptive-icon>\n",
    )
    .into()
}

fn build_pwa_manifest(app_name: &str, theme_hex: &str, icons: &[(&str, u32, &str)]) -> String {
    let icon_entries: Vec<serde_json::Value> = icons
        .iter()
        .map(|(filename, size, purpose)| {
            serde_json::json!({
                "src": filename,
                "sizes": format!("{size}x{size}"),
                "type": "image/png",
                "purpose": purpose,
            })
        })
        .collect();

    let doc = serde_json::json!({
        "name": app_name,
        "short_name": app_name,
        "display": "standalone",
        "background_color": theme_hex,
        "theme_color": theme_hex,
        "icons": icon_entries,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".into())
}

fn hex_rgb(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn scale_cover(img: &DynamicImage, target_w: u32, target_h: u32) -> Result<DynamicImage> {
    let (iw, ih) = (img.width(), img.height());
    let sx = target_w as f64 / iw as f64;
    let sy = target_h as f64 / ih as f64;
    let s = sx.max(sy);
    let cw = ((target_w as f64 / s).round() as u32).clamp(1, iw);
    let ch = ((target_h as f64 / s).round() as u32).clamp(1, ih);
    let cx = (iw - cw) / 2;
    let cy = (ih - ch) / 2;
    geometry::scale(img, (cx, cy, cw, ch), target_w, target_h, Filter::Lanczos)
}

fn encode_variant(img: &DynamicImage, fmt: ImageFormat, settings: &Settings, ppi: Option<f32>) -> Result<Vec<u8>> {
    let pic = Picture {
        frames: vec![Frame {
            image: img.clone(),
            delay_ms: 0,
        }],
        icc: None,
        hdr: None,
        exif: None,
        ppi,
        source_format: "png".into(),
        orientation: 1,
        plays: 0,
        touched: true,
        policy: MetadataPolicy::Strip,
        warnings: vec![],
    };
    let bytes = codec::encode(&pic, fmt, settings)?;
    if let Some(dpi) = ppi {
        metadata::embed(
            bytes,
            fmt,
            &metadata::Embed {
                icc: None,
                exif: None,
                ppi: Some(dpi),
                hdr: None,
            },
            false,
        )
    } else {
        Ok(bytes)
    }
}

fn pick_thumbnail_format(formats: &[ImageFormat]) -> ImageFormat {
    for preferred in [
        ImageFormat::Webp,
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::Avif,
    ] {
        if formats.contains(&preferred) {
            return preferred;
        }
    }
    formats.first().copied().unwrap_or(ImageFormat::Jpeg)
}

fn extract_palette(img: &DynamicImage, max_colours: usize) -> Vec<String> {
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    if w == 0 || h == 0 {
        return vec!["#000000".into()];
    }

    let step_x = (w / 128).max(1);
    let step_y = (h / 128).max(1);
    // 5-bit per channel quantization buckets accumulating pixel counts and channel sums.
    let mut buckets: HashMap<(u8, u8, u8), ColourBucket> = HashMap::new();

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = rgba.get_pixel(x, y).0;
            if p[3] >= 16 {
                let key = (p[0] >> 3, p[1] >> 3, p[2] >> 3);
                let entry = buckets.entry(key).or_default();
                entry.count += 1;
                entry.r += p[0] as u64;
                entry.g += p[1] as u64;
                entry.b += p[2] as u64;
            }
            x += step_x;
        }
        y += step_y;
    }

    if buckets.is_empty() {
        return vec!["#000000".into()];
    }

    let mut ranked: Vec<((u8, u8, u8), ColourBucket)> = buckets.into_iter().collect();
    ranked.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));

    let candidates: Vec<[u8; 3]> = ranked
        .into_iter()
        .map(|(_, b)| [(b.r / b.count) as u8, (b.g / b.count) as u8, (b.b / b.count) as u8])
        .collect();

    let mut chosen: Vec<[u8; 3]> = Vec::with_capacity(max_colours);
    for min_dist_sq in [36i32 * 36, 16 * 16, 1] {
        for &c in &candidates {
            if chosen.len() >= max_colours {
                break;
            }
            let far_enough = chosen.iter().all(|p| rgb_dist_sq(*p, c) >= min_dist_sq);
            if far_enough {
                chosen.push(c);
            }
        }
        if chosen.len() >= max_colours {
            break;
        }
    }

    chosen
        .into_iter()
        .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
        .collect()
}

fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> i32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    dr * dr + dg * dg + db * db
}

fn build_palette_css(palette: &[String]) -> String {
    let mut out = String::from(":root {\n");
    for (idx, hex) in palette.iter().enumerate() {
        let _ = writeln!(&mut out, "  --palette-{}: {hex};", idx + 1);
    }
    out.push_str("}\n");
    out
}

fn format_mime(fmt: ImageFormat) -> &'static str {
    match fmt {
        ImageFormat::Avif => "image/avif",
        ImageFormat::Webp => "image/webp",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Png => "image/png",
        ImageFormat::Gif => "image/gif",
        ImageFormat::Tiff => "image/tiff",
        ImageFormat::Bmp => "image/bmp",
        ImageFormat::Ico => "image/x-icon",
    }
}

fn format_priority(fmt: ImageFormat) -> u8 {
    match fmt {
        ImageFormat::Avif => 0,
        ImageFormat::Webp => 1,
        ImageFormat::Png => 2,
        ImageFormat::Jpeg => 3,
        ImageFormat::Gif => 4,
        ImageFormat::Tiff => 5,
        ImageFormat::Bmp => 6,
        ImageFormat::Ico => 7,
    }
}

fn build_srcset_html(
    formats: &[ImageFormat],
    responsive_by_format: &BTreeMap<usize, Vec<ResponsiveVariant>>,
    assets: &[GeneratedAsset],
) -> Option<String> {
    type SrcsetEntry = (u32, u32, String);
    type SrcsetGroups = Vec<(ImageFormat, Vec<SrcsetEntry>)>;
    let mut groups: SrcsetGroups = Vec::new();
    for (&fmt_idx, items) in responsive_by_format {
        let Some(&fmt) = formats.get(fmt_idx) else {
            continue;
        };
        // Keep one entry per unique output pixel width, preferring 1x when widths coincide.
        let mut by_width: BTreeMap<u32, (u32, String, u8)> = BTreeMap::new();
        for item in items {
            let replace = match by_width.get(&item.width) {
                None => true,
                Some((_, _, prev_d)) => item.density < *prev_d,
            };
            if replace {
                by_width.insert(item.width, (item.height, item.path.clone(), item.density));
            }
        }
        let entries: Vec<SrcsetEntry> = by_width.into_iter().map(|(w, (h, p, _))| (w, h, p)).collect();
        if !entries.is_empty() {
            groups.push((fmt, entries));
        }
    }

    groups.sort_by_key(|(fmt, _)| format_priority(*fmt));

    if groups.is_empty() {
        let fallback = assets.first()?;
        return Some(format!(
            "<picture>\n  <img src=\"{}\" width=\"{}\" height=\"{}\" loading=\"lazy\" decoding=\"async\" alt=\"\">\n</picture>\n",
            escape_attr(&fallback.relative_path),
            fallback.width,
            fallback.height
        ));
    }

    // Choose the most broadly compatible generated format as the <img> fallback.
    let fallback_idx = [
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::Webp,
        ImageFormat::Avif,
    ]
    .iter()
    .find_map(|pref| groups.iter().position(|(f, _)| f == pref))
    .unwrap_or(groups.len() - 1);

    let mut out = String::from("<picture>\n");
    for (idx, (fmt, entries)) in groups.iter().enumerate() {
        if idx == fallback_idx {
            continue;
        }
        let srcset = format_srcset(entries);
        let _ = writeln!(
            &mut out,
            "  <source type=\"{}\" srcset=\"{}\" sizes=\"100vw\">",
            format_mime(*fmt),
            escape_attr(&srcset)
        );
    }

    let (_, fallback_entries) = &groups[fallback_idx];
    let default_entry = fallback_entries.last()?;
    let fallback_srcset = format_srcset(fallback_entries);
    let _ = writeln!(
        &mut out,
        "  <img src=\"{}\" srcset=\"{}\" sizes=\"100vw\" width=\"{}\" height=\"{}\" loading=\"lazy\" decoding=\"async\" alt=\"\">",
        escape_attr(&default_entry.2),
        escape_attr(&fallback_srcset),
        default_entry.0,
        default_entry.1
    );
    out.push_str("</picture>\n");
    Some(out)
}

fn format_srcset(entries: &[(u32, u32, String)]) -> String {
    entries
        .iter()
        .map(|(w, _, path)| format!("{path} {w}w"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    !path.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
}

fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn join_relative(base_dir: &str, rel: &str) -> String {
    let trimmed = rel.trim_start_matches("./");
    if base_dir.is_empty() {
        trimmed.to_string()
    } else {
        format!("{base_dir}/{trimmed}")
    }
}

fn verify_asset_bytes(asset: &GeneratedAsset, issues: &mut Vec<String>) {
    let fmt = asset.format.to_ascii_lowercase();
    match fmt.as_str() {
        "ico" => verify_ico_bytes(asset, issues),
        "icns" => verify_icns_bytes(asset, issues),
        "png" | "jpg" | "jpeg" | "webp" | "avif" | "gif" | "bmp" | "tiff" => match decode::decode(&asset.bytes, None) {
            Ok(pic) => {
                let (w, h) = pic.size();
                if (w, h) != (asset.width, asset.height) {
                    issues.push(format!(
                        "{}: decoded {}×{}, declared {}×{}",
                        asset.relative_path, w, h, asset.width, asset.height
                    ));
                }
            }
            Err(e) => issues.push(format!("{}: failed to decode {fmt}: {e}", asset.relative_path)),
        },
        other => issues.push(format!("{}: unsupported format “{other}”", asset.relative_path)),
    }
}

fn verify_ico_bytes(asset: &GeneratedAsset, issues: &mut Vec<String>) {
    let b = &asset.bytes;
    if b.len() < 6 {
        issues.push(format!("{}: ICO header truncated", asset.relative_path));
        return;
    }
    let reserved = u16::from_le_bytes([b[0], b[1]]);
    let kind = u16::from_le_bytes([b[2], b[3]]);
    let count = u16::from_le_bytes([b[4], b[5]]) as usize;
    if reserved != 0 || kind != 1 || count == 0 {
        issues.push(format!("{}: invalid ICO header", asset.relative_path));
        return;
    }
    let Some(dir_end) = count.checked_mul(16).and_then(|n| n.checked_add(6)) else {
        issues.push(format!("{}: ICO directory overflow", asset.relative_path));
        return;
    };
    if dir_end > b.len() {
        issues.push(format!("{}: ICO directory truncated", asset.relative_path));
        return;
    }

    let mut max_w = 0u32;
    let mut max_h = 0u32;
    for i in 0..count {
        let base = 6 + i * 16;
        let ew = if b[base] == 0 { 256u32 } else { b[base] as u32 };
        let eh = if b[base + 1] == 0 { 256u32 } else { b[base + 1] as u32 };
        let len = u32::from_le_bytes([b[base + 8], b[base + 9], b[base + 10], b[base + 11]]) as usize;
        let off = u32::from_le_bytes([b[base + 12], b[base + 13], b[base + 14], b[base + 15]]) as usize;
        let Some(end) = off.checked_add(len) else {
            issues.push(format!("{}: ICO entry {i} offset overflow", asset.relative_path));
            return;
        };
        let Some(payload) = b.get(off..end) else {
            issues.push(format!("{}: ICO entry {i} out of bounds", asset.relative_path));
            return;
        };
        if payload.starts_with(b"\x89PNG\r\n\x1a\n") {
            match image::codecs::png::PngDecoder::new(Cursor::new(payload)) {
                Ok(dec) => {
                    let (pw, ph) = dec.dimensions();
                    if (pw, ph) != (ew, eh) {
                        issues.push(format!(
                            "{}: ICO entry {i} PNG is {pw}×{ph}, directory says {ew}×{eh}",
                            asset.relative_path
                        ));
                    }
                }
                Err(e) => issues.push(format!("{}: ICO entry {i} PNG invalid: {e}", asset.relative_path)),
            }
        }
        max_w = max_w.max(ew);
        max_h = max_h.max(eh);
    }

    if let Err(e) = ImageReader::with_format(Cursor::new(b), image::ImageFormat::Ico).into_decoder() {
        issues.push(format!("{}: ICO decoder rejected container: {e}", asset.relative_path));
    }

    if (max_w, max_h) != (asset.width, asset.height) {
        issues.push(format!(
            "{}: ICO max entry is {max_w}×{max_h}, declared {}×{}",
            asset.relative_path, asset.width, asset.height
        ));
    }
}

fn verify_icns_bytes(asset: &GeneratedAsset, issues: &mut Vec<String>) {
    let b = &asset.bytes;
    if b.len() < 8 || &b[0..4] != b"icns" {
        issues.push(format!("{}: invalid ICNS magic header", asset.relative_path));
        return;
    }
    let declared_len = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
    if declared_len != b.len() {
        issues.push(format!(
            "{}: ICNS header length {declared_len} does not match file size {}",
            asset.relative_path,
            b.len()
        ));
        return;
    }

    let mut pos = 8usize;
    let mut chunks = 0usize;
    let mut max_w = 0u32;
    let mut max_h = 0u32;
    while pos < b.len() {
        let Some(header_end) = pos.checked_add(8) else {
            issues.push(format!("{}: ICNS chunk header overflow at {pos}", asset.relative_path));
            return;
        };
        let Some(header) = b.get(pos..header_end) else {
            issues.push(format!("{}: truncated ICNS chunk header at {pos}", asset.relative_path));
            return;
        };
        let tag = [header[0], header[1], header[2], header[3]];
        let chunk_len = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if chunk_len < 8 {
            issues.push(format!(
                "{}: invalid ICNS chunk length {chunk_len}",
                asset.relative_path
            ));
            return;
        }
        let Some(end) = pos.checked_add(chunk_len) else {
            issues.push(format!("{}: ICNS chunk length overflow", asset.relative_path));
            return;
        };
        let Some(payload) = b.get(header_end..end) else {
            issues.push(format!("{}: ICNS chunk extends past EOF", asset.relative_path));
            return;
        };
        chunks += 1;
        if let Some(expected) = icns_expected_edge(&tag) {
            match image::codecs::png::PngDecoder::new(Cursor::new(payload)) {
                Ok(dec) => {
                    let (pw, ph) = dec.dimensions();
                    if pw != expected || ph != expected {
                        issues.push(format!(
                            "{}: ICNS chunk {} is {pw}×{ph}, expected {expected}×{expected}",
                            asset.relative_path,
                            String::from_utf8_lossy(&tag)
                        ));
                    }
                    max_w = max_w.max(pw);
                    max_h = max_h.max(ph);
                }
                Err(e) => issues.push(format!(
                    "{}: ICNS chunk {} failed PNG decode: {e}",
                    asset.relative_path,
                    String::from_utf8_lossy(&tag)
                )),
            }
        }
        pos = end;
    }

    if chunks == 0 {
        issues.push(format!("{}: ICNS contains no chunks", asset.relative_path));
        return;
    }
    if (max_w, max_h) != (asset.width, asset.height) {
        issues.push(format!(
            "{}: ICNS max entry is {max_w}×{max_h}, declared {}×{}",
            asset.relative_path, asset.width, asset.height
        ));
    }
}

fn icns_expected_edge(tag: &[u8; 4]) -> Option<u32> {
    ICNS_CHUNKS.iter().find(|(t, _)| t == tag).map(|(_, px)| *px)
}

fn verify_ios_contents_json(
    path: &str,
    base_dir: &str,
    content: &str,
    assets: &HashMap<&str, &GeneratedAsset>,
    issues: &mut Vec<String>,
) {
    let val: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            issues.push(format!("{path}: invalid JSON: {e}"));
            return;
        }
    };
    let Some(images) = val.get("images").and_then(|v| v.as_array()) else {
        issues.push(format!("{path}: missing images array"));
        return;
    };
    for entry in images {
        if let Some(filename) = entry.get("filename").and_then(|v| v.as_str()) {
            let resolved = join_relative(base_dir, filename);
            if !assets.contains_key(resolved.as_str()) {
                issues.push(format!("{path}: referenced file “{resolved}” is missing from bundle"));
            }
        }
    }
}

fn verify_web_manifest(
    path: &str,
    base_dir: &str,
    content: &str,
    assets: &HashMap<&str, &GeneratedAsset>,
    issues: &mut Vec<String>,
) {
    let val: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            issues.push(format!("{path}: invalid JSON: {e}"));
            return;
        }
    };
    let Some(icons) = val.get("icons").and_then(|v| v.as_array()) else {
        issues.push(format!("{path}: missing icons array"));
        return;
    };
    for entry in icons {
        let Some(src) = entry.get("src").and_then(|v| v.as_str()) else {
            issues.push(format!("{path}: icon entry missing src"));
            continue;
        };
        let resolved = join_relative(base_dir, src);
        match assets.get(resolved.as_str()) {
            None => issues.push(format!("{path}: referenced icon “{resolved}” is missing from bundle")),
            Some(asset) => {
                if let Some(sizes) = entry.get("sizes").and_then(|v| v.as_str()) {
                    let expected = format!("{}x{}", asset.width, asset.height);
                    if sizes != expected {
                        issues.push(format!(
                            "{path}: icon “{resolved}” declares sizes {sizes}, actual {expected}"
                        ));
                    }
                }
            }
        }
    }
}

fn verify_html_references(
    path: &str,
    base_dir: &str,
    content: &str,
    assets: &HashMap<&str, &GeneratedAsset>,
    issues: &mut Vec<String>,
) {
    for src in extract_html_attr_values(content, "src") {
        let resolved = join_relative(base_dir, &src);
        if !assets.contains_key(resolved.as_str()) {
            issues.push(format!("{path}: referenced src “{resolved}” is missing from bundle"));
        }
    }
    for srcset in extract_html_attr_values(content, "srcset") {
        for item in srcset.split(',') {
            let Some(url) = item.split_whitespace().next() else {
                continue;
            };
            let resolved = join_relative(base_dir, url);
            if !assets.contains_key(resolved.as_str()) {
                issues.push(format!("{path}: referenced srcset “{resolved}” is missing from bundle"));
            }
        }
    }
}

fn extract_html_attr_values(html: &str, attr: &str) -> Vec<String> {
    let mut values = Vec::new();
    let needle = format!("{attr}=\"");
    let bytes = html.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = html[pos..].find(&needle) {
        let abs = pos + rel;
        // Ensure we matched an attribute boundary, not e.g. `srcset` when searching for `src`.
        let valid_boundary = abs == 0 || bytes[abs - 1].is_ascii_whitespace() || bytes[abs - 1] == b'<';
        let start = abs + needle.len();
        if let Some(end_rel) = html[start..].find('"') {
            if valid_boundary {
                values.push(html[start..start + end_rel].to_string());
            }
            pos = start + end_rel + 1;
        } else {
            break;
        }
    }
    values
}

/// Pure-Rust SHA-256 (FIPS 180-4) returning a lowercase hex digest.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for (slot, word) in w[..16].iter_mut().zip(chunk.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (&k, &wi) in K.iter().zip(&w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(k).wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_transparent_png(size: u32) -> Vec<u8> {
        let mut img = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
        let margin = size / 4;
        for y in margin..(size - margin) {
            for x in margin..(size - margin) {
                img.put_pixel(x, y, Rgba([32, 128, 220, 255]));
            }
        }
        encode_rgba_png(&img).unwrap()
    }

    fn synthetic_colour_quadrant_png(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, y| match (x < w / 2, y < h / 2) {
            (true, true) => Rgba([220, 40, 40, 255]),
            (false, true) => Rgba([30, 170, 60, 255]),
            (true, false) => Rgba([35, 90, 220, 255]),
            (false, false) => Rgba([235, 195, 30, 255]),
        });
        encode_rgba_png(&img).unwrap()
    }

    #[test]
    fn sha256_matches_fips_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn icon_pack_generates_valid_ico_icns_ios_android_pwa_and_warns_on_small_source() {
        let src = synthetic_transparent_png(256);
        let opts = IconPackOptions {
            app_name: "Demo".into(),
            padding_percent: 5.0,
            background_hex: None,
            mask_shape: MaskShape::Square,
            include_favicon: true,
            include_ico: true,
            include_icns: true,
            include_ios: true,
            include_android: true,
            include_pwa: true,
            adaptive_foreground_bytes: None,
            adaptive_background_hex: Some("#112233".into()),
        };

        let bundle = generate_icon_pack(&src, &opts).unwrap();
        assert!(bundle.failed.is_empty());

        // Must warn about small source and synthesized adaptive layers, but not transparency or aspect.
        assert!(bundle.warnings.iter().any(|w| w.code == "low-source-resolution"));
        assert!(bundle.warnings.iter().any(|w| w.code == "adaptive-layers-synthesized"));
        assert!(!bundle.warnings.iter().any(|w| w.code == "non-square-source"));
        assert!(!bundle.warnings.iter().any(|w| w.code == "no-source-transparency"));

        // ICO container header check (3 PNG entries: 16, 32, 48).
        let ico = bundle.assets.iter().find(|a| a.relative_path == "favicon.ico").unwrap();
        assert_eq!(&ico.bytes[0..6], &[0, 0, 1, 0, 3, 0]);
        assert_eq!((ico.width, ico.height), (48, 48));

        // ICNS container magic + length + all 8 OSType chunks.
        let icns = bundle
            .assets
            .iter()
            .find(|a| a.relative_path == "AppIcon.icns")
            .unwrap();
        assert_eq!(&icns.bytes[0..4], b"icns");
        let declared_len = u32::from_be_bytes([icns.bytes[4], icns.bytes[5], icns.bytes[6], icns.bytes[7]]) as usize;
        assert_eq!(declared_len, icns.bytes.len());
        for (tag, _) in ICNS_CHUNKS {
            assert!(
                icns.bytes.windows(4).any(|w| w == tag),
                "missing ICNS chunk {}",
                String::from_utf8_lossy(tag)
            );
        }

        // iOS Contents.json must reference every generated iOS icon.
        let contents_json = bundle
            .text_files
            .iter()
            .find(|(p, _)| p == "AppIcon.appiconset/Contents.json")
            .map(|(_, c)| c)
            .unwrap();
        let parsed_ios: serde_json::Value = serde_json::from_str(contents_json).unwrap();
        let referenced_ios: HashSet<String> = parsed_ios["images"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["filename"].as_str().map(str::to_owned))
            .collect();
        for &size in IOS_SIZES {
            let name = format!("icon-{size}.png");
            assert!(referenced_ios.contains(&name), "Contents.json missing {name}");
            assert!(bundle
                .assets
                .iter()
                .any(|a| a.relative_path == format!("AppIcon.appiconset/{name}")));
        }

        // Android adaptive XML + mipmap icons.
        assert!(bundle
            .text_files
            .iter()
            .any(|(p, c)| p == "android/mipmap-anydpi-v26/ic_launcher.xml" && c.contains("<adaptive-icon")));
        for &(density, launcher_px, adaptive_px) in ANDROID_DENSITIES {
            let launcher = bundle
                .assets
                .iter()
                .find(|a| a.relative_path == format!("android/mipmap-{density}/ic_launcher.png"))
                .unwrap();
            assert_eq!((launcher.width, launcher.height), (launcher_px, launcher_px));
            let fg = bundle
                .assets
                .iter()
                .find(|a| a.relative_path == format!("android/mipmap-{density}/ic_launcher_foreground.png"))
                .unwrap();
            assert_eq!((fg.width, fg.height), (adaptive_px, adaptive_px));
            let bg = bundle
                .assets
                .iter()
                .find(|a| a.relative_path == format!("android/mipmap-{density}/ic_launcher_background.png"))
                .unwrap();
            assert_eq!((bg.width, bg.height), (adaptive_px, adaptive_px));
        }

        // PWA manifest.webmanifest references every generated PWA icon.
        let manifest_text = bundle
            .text_files
            .iter()
            .find(|(p, _)| p == "pwa/manifest.webmanifest")
            .map(|(_, c)| c)
            .unwrap();
        let parsed_pwa: serde_json::Value = serde_json::from_str(manifest_text).unwrap();
        let pwa_icons = parsed_pwa["icons"].as_array().unwrap();
        assert_eq!(pwa_icons.len(), 3);
        for expected in ["icon-192.png", "icon-512.png", "icon-512-maskable.png"] {
            assert!(pwa_icons
                .iter()
                .any(|i| i["src"] == expected && i["type"] == "image/png"));
        }

        // Transparency preservation check on standard icon output.
        let pwa_192 = bundle
            .assets
            .iter()
            .find(|a| a.relative_path == "pwa/icon-192.png")
            .unwrap();
        let decoded = decode::decode(&pwa_192.bytes, None).unwrap().image().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0[3], 0);
        assert_eq!(decoded.get_pixel(96, 96).0[3], 255);

        let issues = verify_bundle(&bundle).unwrap();
        assert!(issues.is_empty(), "unexpected verification issues: {issues:?}");
    }

    #[test]
    fn web_bundle_verifies_every_declared_size_and_srcset_reference() {
        let src = synthetic_colour_quadrant_png(640, 480);
        let opts = WebBundleOptions {
            stem: "hero".into(),
            widths: vec![160, 320],
            densities: vec![1, 2],
            formats: vec![
                ImageFormat::Webp,
                ImageFormat::Avif,
                ImageFormat::Jpeg,
                ImageFormat::Png,
            ],
            quality: 80,
            include_thumbnail: true,
            include_social_og: true,
            include_print_4x6: true,
            emit_srcset_html: true,
            emit_css_palette: true,
        };

        let bundle = generate_web_bundle(&src, &opts).unwrap();
        assert!(bundle.failed.is_empty(), "unexpected failures: {:?}", bundle.failed);

        let issues = verify_bundle(&bundle).unwrap();
        assert!(issues.is_empty(), "unexpected verification issues: {issues:?}");

        // Verify OG preview and 4x6 print photo dimensions and 300 DPI.
        let og = bundle.assets.iter().find(|a| a.relative_path == "hero-og.jpg").unwrap();
        assert_eq!((og.width, og.height), (1200, 630));

        let print = bundle
            .assets
            .iter()
            .find(|a| a.relative_path == "hero-print-4x6.jpg")
            .unwrap();
        assert_eq!((print.width, print.height), (1800, 1200));
        assert_eq!(metadata::ppi(&print.bytes, None), Some(300.0));

        // Verify snippet.html and palette.css.
        let html = bundle
            .text_files
            .iter()
            .find(|(p, _)| p == "snippet.html")
            .map(|(_, c)| c)
            .unwrap();
        assert!(html.contains("<picture>"));
        assert!(html.contains("<source type=\"image/avif\""));
        assert!(html.contains("<source type=\"image/webp\""));
        assert!(html.contains("<img src=\""));

        let css = bundle
            .text_files
            .iter()
            .find(|(p, _)| p == "palette.css")
            .map(|(_, c)| c)
            .unwrap();
        assert!(css.contains(":root {"));
        assert!(css.contains("--palette-1: #"));
        assert!(css.contains("--palette-4: #"));

        // Removing a referenced asset must be caught by verify_bundle.
        let mut broken = bundle.clone();
        broken.assets.retain(|a| a.relative_path != "hero-320w.jpg");
        let broken_issues = verify_bundle(&broken).unwrap();
        assert!(
            broken_issues.iter().any(|m| m.contains("hero-320w.jpg")),
            "expected missing reference error, got {broken_issues:?}"
        );
    }

    #[test]
    fn profile_round_trips_and_retries_only_selected_variants() {
        let src = synthetic_colour_quadrant_png(320, 320);
        let profile = AssetProfile {
            version: ASSET_PROFILE_VERSION,
            name: "launch-kit".into(),
            icon_pack: Some(IconPackOptions {
                include_icns: false,
                include_ios: false,
                include_android: false,
                ..IconPackOptions::default()
            }),
            web_bundle: Some(WebBundleOptions {
                stem: "cover".into(),
                widths: vec![160, 320],
                densities: vec![1],
                formats: vec![ImageFormat::Webp, ImageFormat::Jpeg],
                quality: 80,
                include_thumbnail: true,
                include_social_og: false,
                include_print_4x6: false,
                emit_srcset_html: true,
                emit_css_palette: true,
            }),
        };

        let json = serde_json::to_string_pretty(&profile).unwrap();
        let restored: AssetProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(profile, restored);

        let (full_bundle, full_manifest) = run_profile(&src, &restored, None).unwrap();
        assert_eq!(full_manifest.profile_name, "launch-kit");
        assert_eq!(full_manifest.entries.len(), full_bundle.assets.len());
        assert!(verify_bundle(&full_bundle).unwrap().is_empty());

        let retry = vec!["pwa/icon-192.png".to_string(), "cover-160w.webp".to_string()];
        let (retry_bundle, retry_manifest) = run_profile(&src, &restored, Some(&retry)).unwrap();
        assert_eq!(retry_bundle.assets.len(), 2);
        assert_eq!(retry_manifest.entries.len(), 2);
        assert!(retry_bundle.text_files.is_empty());
        assert!(verify_bundle(&retry_bundle).unwrap().is_empty());

        for path in &retry {
            let full_entry = full_manifest.entries.iter().find(|e| &e.relative_path == path).unwrap();
            let retry_entry = retry_manifest
                .entries
                .iter()
                .find(|e| &e.relative_path == path)
                .unwrap();
            assert_eq!(full_entry.sha256, retry_entry.sha256);
        }
    }

    #[test]
    fn verify_bundle_handles_corrupt_ico_and_icns_without_panicking() {
        let corrupt_ico = make_asset(
            "favicon.ico".into(),
            48,
            48,
            "ico",
            b"\x00\x00\x01\x00\x01\x00".to_vec(),
        );
        let corrupt_icns = make_asset(
            "AppIcon.icns".into(),
            1024,
            1024,
            "icns",
            b"icns\x00\x00\x00\x10ic10\x00\x00\x00\x04".to_vec(),
        );
        let bundle = AssetBundle {
            version: ASSET_BUNDLE_VERSION,
            assets: vec![corrupt_ico, corrupt_icns],
            text_files: vec![],
            warnings: vec![],
            failed: vec![],
        };
        let issues = verify_bundle(&bundle).unwrap();
        assert!(
            issues.len() >= 2,
            "expected issues for both corrupt containers: {issues:?}"
        );
    }
}
