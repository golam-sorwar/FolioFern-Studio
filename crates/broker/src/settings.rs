//! Settings, recipes and folder rules as small private JSON files.
use crate::{command::Sides, print::PrintOptions};
use ff_core::{
    recipe::{Conflict, Recipe},
    Anchor, FfError, OcrProfile, PrintSetup, ResizeMode, Resource, Result,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ts_rs::TS;

macro_rules! choice { ($n:ident { $f:ident $(, $r:ident)* }) => {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
    #[serde(rename_all = "lowercase")]
    #[ts(export)]
    pub enum $n { #[default] $f $(, $r)* }
}; }
choice!(Theme {
    System,
    Light,
    Dark,
    Contrast
});
choice!(Motion { System, Reduced, Full });
choice!(LengthUnit { Mm, Cm, In });

/// A size a person uses often, with how a picture of another shape is made to fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct SavedSize {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub ppi: Option<f32>,
    #[serde(default)]
    pub mode: ResizeMode,
    #[serde(default)]
    pub anchor: Anchor,
    pub background: Option<String>,
    /// What a place that takes the picture asks for besides its size.
    pub format: Option<ff_core::ImageFormat>,
    pub max_bytes: Option<u64>,
    pub lossless: Option<bool>,
    pub policy: Option<ff_core::MetadataPolicy>,
}
impl SavedSize {
    fn fits(&self) -> bool {
        let side = |v| (1..=65_000).contains(&v);
        let named = !self.name.trim().is_empty() && self.name.len() <= 80 && !self.name.chars().any(char::is_control);
        named
            && side(self.width)
            && side(self.height)
            && self.ppi.is_none_or(|p| (1.0..=10_000.0).contains(&p))
            && (self.lossless != Some(true)
                || (self.format == Some(ff_core::ImageFormat::Webp) && self.max_bytes.is_none()))
            && self.max_bytes.is_none_or(|n| (1_000..=1 << 40).contains(&n))
            && self.background.as_ref().is_none_or(|b| b.len() <= 9)
    }
}

/// A way of printing kept under a name. Pages, copies and the printer are chosen each time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedPrint {
    pub name: String,
    pub setup: PrintSetup,
    #[serde(default)]
    pub sides: Sides,
    #[serde(default)]
    pub options: PrintOptions,
}
impl SavedPrint {
    fn fits(&self) -> bool {
        let short = |t: &str| t.len() <= 80 && !t.chars().any(char::is_control);
        !self.name.trim().is_empty()
            && short(&self.name)
            && self.setup.pages.len() <= 200
            && [&self.options.paper, &self.options.tray]
                .into_iter()
                .flatten()
                .all(|t| short(t))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    pub theme: Theme,
    pub motion: Motion,
    pub language: String,
    pub units: LengthUnit,
    pub resource: Resource,
    pub conflict: Conflict,
    /// The list of opened and saved files stays on this computer and can be cleared at any time.
    pub keep_recents: bool,
    /// Keeps the list of unsaved edits until a document is saved or closed, so a crash loses nothing.
    pub keep_unsaved: bool,
    pub check_updates: bool,
    pub download_updates: bool,
    pub favourites: Vec<String>,
    /// Name written on new comments.
    pub author: String,
    /// Command name to key combination, only for changed shortcuts.
    pub shortcuts: BTreeMap<String, String>,
    pub sidebar_collapsed: bool,
    /// Languages offered first when text is recognised. One that is not installed stays chosen.
    pub ocr_languages: Vec<String>,
    /// Picture sizes kept under a name.
    pub sizes: Vec<SavedSize>,
    /// Ways of printing kept under a name.
    pub prints: Vec<SavedPrint>,
    pub ocr_favourites: Vec<String>,
    pub ocr_recent: Vec<String>,
    pub ocr_profile: OcrProfile,
    pub clip_email: ClipLimit,
    pub clip_messaging: ClipLimit,
    pub markdown: MarkdownView,
    /// Sidebar shortcuts. Nothing is pinned unless the person chooses it.
    #[serde(default)]
    pub pins: Vec<String>,
    /// `kept` is an older Home. `fresh` is a profile created with the newer shortcuts.
    #[serde(default = "kept_home")]
    pub home_set: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            motion: Motion::System,
            language: "en".into(),
            units: LengthUnit::Mm,
            resource: Resource::Auto,
            conflict: Conflict::Number,
            keep_recents: true,
            keep_unsaved: true,
            check_updates: false,
            download_updates: false,
            favourites: [
                "edit-pdf",
                "merge",
                "compress-pdf",
                "resize-image",
                "compress-image",
                "convert",
            ]
            .map(String::from)
            .to_vec(),
            author: "Reviewer".into(),
            shortcuts: BTreeMap::new(),
            sidebar_collapsed: false,
            ocr_languages: vec!["eng".into()],
            sizes: vec![],
            prints: vec![],
            ocr_favourites: vec![],
            ocr_recent: vec![],
            ocr_profile: OcrProfile::Any,
            clip_email: ClipLimit {
                bytes: Some(20_000_000),
                height: 480,
            },
            clip_messaging: ClipLimit {
                bytes: Some(16_000_000),
                height: 720,
            },
            markdown: MarkdownView::default(),
            pins: Vec::new(),
            home_set: "fresh".into(),
        }
    }
}

fn kept_home() -> String {
    "kept".into()
}
/// How Markdown documents are shown, as last chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct MarkdownView {
    /// `read`, `source`, `split` or `print`.
    pub mode: String,
    /// Height of the letters in pixels.
    pub size: f32,
    /// Lines per height of the letters.
    pub leading: f32,
    /// Longest line in letters. Zero uses the whole width.
    pub width: u32,
    pub side: bool,
    pub typewriter: bool,
    pub focus: bool,
}
impl Default for MarkdownView {
    fn default() -> Self {
        Self {
            mode: "split".into(),
            size: 15.0,
            leading: 1.6,
            width: 80,
            side: true,
            typewriter: false,
            focus: false,
        }
    }
}
impl MarkdownView {
    fn fits(&self) -> bool {
        ["read", "source", "split", "print"].contains(&self.mode.as_str())
            && (8.0..=40.0).contains(&self.size)
            && (1.0..=3.0).contains(&self.leading)
            && self.width <= 400
    }
}
/// What a video for one purpose may measure, as last chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClipLimit {
    /// No limit when missing.
    #[ts(type = "number | null")]
    pub bytes: Option<u64>,
    pub height: u32,
}
impl ClipLimit {
    fn fits(&self) -> bool {
        (2..=16_384).contains(&self.height) && self.bytes.is_none_or(|b| (1000..=1 << 50).contains(&b))
    }
}

impl Settings {
    pub fn check(&self) -> Result<()> {
        let ok = self.author.len() <= 80
            && !self.author.chars().any(char::is_control)
            && self.favourites.len() <= 1000
            && self.shortcuts.len() <= 100
            && self.sizes.len() <= 100
            && self.sizes.iter().all(SavedSize::fits)
            && self.clip_email.fits()
            && self.clip_messaging.fits()
            && self.markdown.fits()
            && self.prints.len() <= 100
            && self.prints.iter().all(SavedPrint::fits)
            && self.language.len() <= 12
            && matches!(self.home_set.as_str(), "kept" | "fresh")
            && self.pins.len() <= 40
            && self
                .pins
                .iter()
                .all(|id| (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            && [&self.ocr_languages, &self.ocr_favourites, &self.ocr_recent]
                .iter()
                .all(|l| l.len() <= 400 && l.iter().all(|i| ff_core::languages::valid_id(i)));
        if ok {
            Ok(())
        } else {
            Err(FfError::invalid("a setting is out of range"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedRecipe {
    pub name: String,
    pub recipe: Recipe,
}

/// Applies a recipe to files that appear in a folder. Always off until switched on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WatchRule {
    /// Empty for a new rule.
    pub id: String,
    pub name: String,
    pub recipe: String,
    pub enabled: bool,
    /// Also looks in folders inside the folder.
    #[serde(default)]
    pub recursive: bool,
    /// Folder grants when saving; display names when listing.
    pub source: String,
    pub target: String,
}

/// Replaces a file completely or not at all.
pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    write_with(path, |f| {
        f.write_all(&serde_json::to_vec_pretty(value).map_err(|_| FfError::invalid("settings"))?)?;
        Ok(())
    })
}
/// Let larger private files stream into the same atomic replacement.
pub(crate) fn write_with(path: &Path, put: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let dir = path.parent().ok_or_else(|| FfError::invalid("settings folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.tmp", ff_jobs::id()));
    let r = (|| -> Result<()> {
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        put(&mut f)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}
pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    read_up_to(path, 4 << 20)
}
pub fn read_up_to<T: DeserializeOwned>(path: &Path, limit: u64) -> Option<T> {
    let m = fs::metadata(path).ok()?;
    if m.len() > limit {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Recipe names become file names, so only plain portable ones are allowed.
pub fn recipe_path(config: &Path, name: &str) -> Result<PathBuf> {
    let n = name.trim();
    if n.is_empty() || n.len() > 80 || ff_export::sanitise(n) != n || n.contains('.') {
        return Err(FfError::invalid("use a short name without special characters"));
    }
    Ok(config.join("recipes").join(format!("{n}.json")))
}
pub fn recipes(config: &Path) -> (Vec<SavedRecipe>, Vec<String>) {
    let (mut good, mut bad) = (vec![], vec![]);
    for e in fs::read_dir(config.join("recipes")).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match fs::read_to_string(&p).ok().and_then(|s| Recipe::parse(&s).ok()) {
            Some(recipe) => good.push(SavedRecipe { name, recipe }),
            None => bad.push(name),
        }
    }
    good.sort_by(|a, b| crate::natural(&a.name, &b.name));
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_of_earlier_versions_still_load() {
        let old = r#"{"theme":"dark","author":"R","sizes":[{"name":"Shop","width":600,"height":400}]}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert!(s.check().is_ok() && s.prints.is_empty());
        assert_eq!((s.theme, s.sizes.len(), s.keep_recents), (Theme::Dark, 1, true));
        assert!(!s.check_updates && !s.download_updates);
        let opted_in = Settings {
            check_updates: true,
            download_updates: true,
            ..s.clone()
        };
        let restored: Settings = serde_json::from_slice(&serde_json::to_vec(&opted_in).unwrap()).unwrap();
        assert_eq!(restored, opted_in);
        assert_eq!(s.home_set, "kept");
        assert!(s.pins.is_empty());
        assert_eq!(Settings::default().home_set, "fresh");
        assert!(Settings::default().pins.is_empty());
    }
    #[test]
    fn a_way_of_printing_is_kept_whole() {
        let p = r#"{"name":"Office","setup":{"paper":[595.28,841.89],"columns":2,"grey":true},"sides":"long-edge","options":{"tray":"Tray2","quality":"draft"}}"#;
        let mut s = Settings {
            prints: vec![serde_json::from_str(p).unwrap()],
            ..Default::default()
        };
        assert!(s.check().is_ok());
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(
            (back.prints[0].sides, back.prints[0].setup.columns),
            (Sides::LongEdge, 2)
        );
        s.prints[0].name = "\n".into();
        assert!(s.check().is_err());
    }
}

#[test]
fn saved_webp_sizes_keep_lossless_separate_from_a_byte_limit() {
    let old = serde_json::json!({"name":"card", "width":600,"height":600,"format":"webp"});
    let mut value = old.clone();
    value["lossless"] = true.into();
    let size: SavedSize = serde_json::from_value(value).unwrap();
    assert!(size.fits());
    assert_eq!(serde_json::to_value(&size).unwrap()["lossless"], true);
    let mut mixed = serde_json::to_value(&size).unwrap();
    mixed["maxBytes"] = 40000.into();
    assert!(!serde_json::from_value::<SavedSize>(mixed).unwrap().fits());
    assert!(serde_json::from_value::<SavedSize>(old).unwrap().fits());
}
