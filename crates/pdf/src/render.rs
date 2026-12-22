//! Narrow binding to a pinned PDFium build without JavaScript or XFA.
use ff_core::{Area, FfError, Result, Word};
use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_uint, c_ulong, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The most memory one drawn page may take, which allows A4 at more than 2000 DPI.
const PIXELS_MIB: u64 = 1536;

type P = *mut c_void;
macro_rules! api {
    ($($n:ident($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { _lib: Library, $($n: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Api {
            fn load(p: &Path) -> std::result::Result<Self, libloading::Error> {
                // SAFETY: signatures follow the public PDFium headers of the pinned build.
                unsafe {
                    let lib = Library::new(p)?;
                    Ok(Self { $($n: *lib.get(concat!(stringify!($n), "\0").as_bytes())?,)* _lib: lib })
                }
            }
        }
    };
}
api! {
    FPDF_InitLibrary();
    FPDF_GetLastError() -> c_ulong;
    FPDF_LoadMemDocument64(*const c_void, usize, *const c_char) -> P;
    FPDF_CloseDocument(P);
    FPDF_GetPageCount(P) -> c_int;
    FPDF_GetDocPermissions(P) -> c_ulong;
    FPDF_LoadPage(P, c_int) -> P;
    FPDF_ClosePage(P);
    FPDF_GetPageWidthF(P) -> f32;
    FPDF_GetPageHeightF(P) -> f32;
    FPDFBitmap_CreateEx(c_int, c_int, c_int, *mut c_void, c_int) -> P;
    FPDFBitmap_FillRect(P, c_int, c_int, c_int, c_int, c_ulong) -> c_int;
    FPDFBitmap_Destroy(P);
    FPDF_RenderPageBitmap(P, P, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_PageToDevice(P, c_int, c_int, c_int, c_int, c_int, c_double, c_double, *mut c_int, *mut c_int) -> c_int;
    FPDFText_LoadPage(P) -> P;
    FPDFText_ClosePage(P);
    FPDFText_CountChars(P) -> c_int;
    FPDFText_GetUnicode(P, c_int) -> c_uint;
    FPDFText_GetLooseCharBox(P, c_int, *mut [f32; 4]) -> c_int;
    FPDF_GetFormType(P) -> c_int;
    FPDFDOC_InitFormFillEnvironment(P, *mut FormInfo) -> P;
    FPDFDOC_ExitFormFillEnvironment(P);
    FORM_OnAfterLoadPage(P, P);
    FORM_OnBeforeClosePage(P, P);
    FPDF_FFLDraw(P, P, P, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_SaveAsCopy(P, *mut FileWrite, c_ulong) -> c_int;
}

/// Callbacks of the form module. None are supplied, so forms can be drawn but never act.
#[repr(C)]
struct FormInfo {
    version: c_int,
    callbacks: [usize; 63],
}

#[repr(C)]
struct FileWrite {
    version: c_int,
    write: unsafe extern "C" fn(*mut FileWrite, *const c_void, c_ulong) -> c_int,
    out: Vec<u8>,
}

/// The library is not thread safe; every call holds this lock.
pub struct Pdfium(Mutex<Api>);
// SAFETY: access is serialised by the mutex.
unsafe impl Send for Pdfium {}
unsafe impl Sync for Pdfium {}

fn candidates() -> Vec<PathBuf> {
    let file = if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    };
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        v.extend([
            dir.join(file),
            dir.join("engines").join(file),
            dir.join("../Frameworks").join(file),
            dir.join("../lib/FolioFern Studio/engines").join(file),
            dir.join("../Resources/engines").join(file),
        ]);
    }
    // Development checkouts only; release builds look beside the executable.
    if cfg!(debug_assertions) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium");
        v.extend([root.join("lib").join(file), root.join("bin").join(file)]);
    }
    v
}

impl Pdfium {
    pub fn get() -> Result<&'static Pdfium> {
        static LIB: OnceLock<Option<Pdfium>> = OnceLock::new();
        LIB.get_or_init(|| {
            let api = candidates()
                .iter()
                .filter(|p| p.is_file())
                .find_map(|p| Api::load(p).ok())?;
            unsafe { (api.FPDF_InitLibrary)() };
            Some(Pdfium(Mutex::new(api)))
        })
        .as_ref()
        .ok_or(FfError::PackMissing { pack: "pdfium".into() })
    }
    pub fn available() -> bool {
        Self::get().is_ok()
    }
    pub fn open(&'static self, bytes: Vec<u8>, password: Option<&str>) -> Result<View> {
        let a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let pw = password
            .map(CString::new)
            .transpose()
            .map_err(|_| FfError::WrongPassword)?;
        let h = unsafe {
            (a.FPDF_LoadMemDocument64)(
                bytes.as_ptr().cast(),
                bytes.len(),
                pw.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            )
        };
        if h.is_null() {
            return Err(match unsafe { (a.FPDF_GetLastError)() } {
                4 if pw.is_none() => FfError::PasswordRequired,
                4 => FfError::WrongPassword,
                _ => FfError::damaged("the document could not be read"),
            });
        }
        let pages = unsafe { (a.FPDF_GetPageCount)(h) }.max(0) as usize;
        // Field values are painted by the form module, not with the page.
        let mut info = Box::new(FormInfo {
            version: 1,
            callbacks: [0; 63],
        });
        let form = if unsafe { (a.FPDF_GetFormType)(h) } == 0 {
            std::ptr::null_mut()
        } else {
            unsafe { (a.FPDFDOC_InitFormFillEnvironment)(h, &mut *info) }
        };
        Ok(View {
            lib: self,
            h,
            form,
            _info: info,
            pages,
            _bytes: bytes,
        })
    }
}

/// An open document. The bytes and form callbacks outlive the native handles.
pub struct View {
    lib: &'static Pdfium,
    h: P,
    form: P,
    _info: Box<FormInfo>,
    pub pages: usize,
    _bytes: Vec<u8>,
}
unsafe impl Send for View {}
impl Drop for View {
    fn drop(&mut self) {
        let a = self.api();
        unsafe {
            if !self.form.is_null() {
                (a.FPDFDOC_ExitFormFillEnvironment)(self.form);
            }
            (a.FPDF_CloseDocument)(self.h)
        }
    }
}

struct Page<'a> {
    a: &'a Api,
    h: P,
    /// Set while the form module holds this page.
    form: P,
}
impl Drop for Page<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.form.is_null() {
                (self.a.FORM_OnBeforeClosePage)(self.h, self.form);
            }
            (self.a.FPDF_ClosePage)(self.h)
        }
    }
}

/// Text of a page with one box per character, in display points.
#[derive(Default, Clone)]
pub struct PageText {
    pub chars: Vec<(char, Area)>,
}

impl View {
    fn api(&self) -> MutexGuard<'_, Api> {
        self.lib.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn page<'a>(&self, a: &'a Api, i: usize) -> Result<Page<'a>> {
        let h = if i < self.pages {
            unsafe { (a.FPDF_LoadPage)(self.h, i as c_int) }
        } else {
            std::ptr::null_mut()
        };
        if h.is_null() {
            Err(FfError::damaged(format!("page {} could not be read", i + 1)))
        } else {
            Ok(Page {
                a,
                h,
                form: std::ptr::null_mut(),
            })
        }
    }
    /// Full rights are reported as every permission bit set; the two lowest bits are reserved.
    pub fn owner(&self) -> bool {
        // PDFium exposes a 32-bit mask through C unsigned long, whose width varies by ABI.
        const RIGHTS: c_ulong = 0xffff_fffc;
        let permissions = unsafe { (self.api().FPDF_GetDocPermissions)(self.h) };
        permissions & RIGHTS == RIGHTS
    }
    pub fn size(&self, i: usize) -> Result<(f32, f32)> {
        let a = self.api();
        let p = self.page(&a, i)?;
        Ok(unsafe { ((a.FPDF_GetPageWidthF)(p.h), (a.FPDF_GetPageHeightF)(p.h)) })
    }

    /// Renders a device-pixel window of the page at `scale` pixels per point. RGBA, opaque white paper.
    #[allow(clippy::too_many_arguments)]
    pub fn tile(
        &self,
        i: usize,
        scale: f32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        annotations: bool,
    ) -> Result<image::RgbaImage> {
        let a = self.api();
        let mut p = self.page(&a, i)?;
        if annotations && !self.form.is_null() {
            unsafe { (a.FORM_OnAfterLoadPage)(p.h, self.form) };
            p.form = self.form;
        }
        let (pw, ph) = unsafe { ((a.FPDF_GetPageWidthF)(p.h), (a.FPDF_GetPageHeightF)(p.h)) };
        let (fw, fh) = ((pw * scale).round().max(1.0), (ph * scale).round().max(1.0));
        if !(fw < 1e6 && fh < 1e6) || w == 0 || h == 0 || w > 1 << 20 || h > 1 << 20 {
            return Err(FfError::invalid(
                "the page would be more than a million pixels wide or high",
            ));
        }
        let need = (w as u64 * h as u64 * 4) >> 20;
        if need > PIXELS_MIB {
            return Err(FfError::MemoryBudget {
                needed_mib: need,
                budget_mib: PIXELS_MIB,
            });
        }
        let mut buf = vec![0u8; w as usize * h as usize * 4];
        unsafe {
            let b = (a.FPDFBitmap_CreateEx)(w as c_int, h as c_int, 4, buf.as_mut_ptr().cast(), w as c_int * 4);
            if b.is_null() {
                return Err(FfError::MemoryBudget {
                    needed_mib: (buf.len() >> 20) as u64,
                    budget_mib: 0,
                });
            }
            (a.FPDFBitmap_FillRect)(b, 0, 0, w as c_int, h as c_int, 0xFFFF_FFFF);
            // REVERSE_BYTE_ORDER yields RGBA; ANNOT paints annotations other than form fields.
            let flags = 0x10 | if annotations { 0x01 } else { 0 };
            (a.FPDF_RenderPageBitmap)(b, p.h, -(x as c_int), -(y as c_int), fw as c_int, fh as c_int, 0, flags);
            if !p.form.is_null() {
                (a.FPDF_FFLDraw)(
                    p.form,
                    b,
                    p.h,
                    -(x as c_int),
                    -(y as c_int),
                    fw as c_int,
                    fh as c_int,
                    0,
                    flags,
                );
            }
            (a.FPDFBitmap_Destroy)(b);
        }
        buf.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        image::RgbaImage::from_raw(w, h, buf).ok_or_else(|| FfError::invalid("the requested view is too large"))
    }
    /// Decode an isolated, unmasked image on transparent paper. A failed
    /// decoder paints nothing, which must never become a valid white image.
    pub(crate) fn opaque_image(&self, w: u32, h: u32) -> Result<Option<image::DynamicImage>> {
        ff_imaging::decode::check_budget(w, h, 4, 3)?;
        let a = self.api();
        let p = self.page(&a, 0)?;
        let mut buf = vec![0u8; w as usize * h as usize * 4];
        // SAFETY: the budget check bounds the stride and dimensions. PDFium
        // borrows the entire BGRA buffer until Destroy. Flag 0x10 returns RGBA.
        unsafe {
            let b = (a.FPDFBitmap_CreateEx)(w as c_int, h as c_int, 4, buf.as_mut_ptr().cast(), w as c_int * 4);
            if b.is_null() {
                return Ok(None);
            }
            (a.FPDF_RenderPageBitmap)(b, p.h, 0, 0, w as c_int, h as c_int, 0, 0x10);
            (a.FPDFBitmap_Destroy)(b);
        }
        if buf.as_chunks::<4>().0.iter().any(|p| p[3] != 255) {
            return Ok(None);
        }
        Ok(image::RgbaImage::from_raw(w, h, buf).map(image::DynamicImage::ImageRgba8))
    }

    pub fn render(&self, i: usize, dpi: f32) -> Result<image::RgbaImage> {
        let (w, h) = self.size(i)?;
        let s = dpi / 72.0;
        let (w, h) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
        ff_imaging::decode::check_budget(w, h, 4, 2)?;
        self.tile(i, s, 0, 0, w, h, true)
    }

    pub fn text(&self, i: usize) -> Result<PageText> {
        let a = self.api();
        let p = self.page(&a, i)?;
        let mut out = PageText::default();
        unsafe {
            let (w, h) = ((a.FPDF_GetPageWidthF)(p.h), (a.FPDF_GetPageHeightF)(p.h));
            let t = (a.FPDFText_LoadPage)(p.h);
            if t.is_null() {
                return Ok(out);
            }
            const K: f32 = 64.0;
            let dev = |x: f32, y: f32| {
                let (mut dx, mut dy) = (0, 0);
                (a.FPDF_PageToDevice)(
                    p.h,
                    0,
                    0,
                    (w * K) as c_int,
                    (h * K) as c_int,
                    0,
                    x as f64,
                    y as f64,
                    &mut dx,
                    &mut dy,
                );
                (dx as f32 / K, dy as f32 / K)
            };
            for n in 0..(a.FPDFText_CountChars)(t).max(0) {
                let unit = (a.FPDFText_GetUnicode)(t, n);
                // Rare characters arrive as two halves.
                let c = match unit {
                    0xDC00..=0xDFFF if n > 0 => {
                        let high = (a.FPDFText_GetUnicode)(t, n - 1);
                        if (0xD800..0xDC00).contains(&high) {
                            continue;
                        }
                        None
                    }
                    0xD800..0xDC00 => {
                        let low = (a.FPDFText_GetUnicode)(t, n + 1);
                        char::decode_utf16([unit as u16, low as u16])
                            .next()
                            .and_then(|c| c.ok())
                    }
                    u => char::from_u32(u),
                }
                .unwrap_or('\u{FFFD}');
                // left, top, right, bottom in page space
                let mut r = [0f32; 4];
                (a.FPDFText_GetLooseCharBox)(t, n, &mut r);
                let (p1, p2) = (dev(r[0], r[1]), dev(r[2], r[3]));
                out.chars.push((
                    c,
                    Area {
                        x: p1.0.min(p2.0),
                        y: p1.1.min(p2.1),
                        w: (p1.0 - p2.0).abs(),
                        h: (p1.1 - p2.1).abs(),
                    },
                ));
            }
            (a.FPDFText_ClosePage)(t);
        }
        Ok(out)
    }

    /// Re-serialises through PDFium's tolerant parser.
    pub fn save_copy(&self) -> Result<Vec<u8>> {
        unsafe extern "C" fn w(f: *mut FileWrite, d: *const c_void, n: c_ulong) -> c_int {
            (*f).out
                .extend_from_slice(std::slice::from_raw_parts(d.cast(), n as usize));
            1
        }
        let mut f = FileWrite {
            version: 1,
            write: w,
            out: vec![],
        };
        let a = self.api();
        // 2 = FPDF_NO_INCREMENTAL
        if unsafe { (a.FPDF_SaveAsCopy)(self.h, &mut f, 2) } == 0 {
            return Err(FfError::damaged("recovery failed"));
        }
        Ok(std::mem::take(&mut f.out))
    }
}

impl PageText {
    pub fn plain(&self) -> String {
        self.chars
            .iter()
            .map(|c| c.0)
            .filter(|c| *c != '\r' && *c != '\0' && *c != '\u{FFFE}')
            .collect()
    }
    pub fn words(&self) -> Vec<Word> {
        let (mut out, mut line): (Vec<Word>, u32) = (vec![], 0);
        let mut cur: Option<Word> = None;
        for (c, a) in &self.chars {
            if c.is_whitespace() || *c == '\0' {
                out.extend(cur.take());
                if *c == '\n' {
                    line += 1;
                }
                continue;
            }
            match &mut cur {
                Some(w) => {
                    w.text.push(*c);
                    w.area = union(&w.area, a);
                }
                None => {
                    cur = Some(Word {
                        text: c.to_string(),
                        area: *a,
                        line,
                    })
                }
            }
        }
        out.extend(cur);
        out
    }
    /// Letters in reading order with their positions in `chars`. Line ends count as a single space, so phrases
    /// match across lines.
    pub fn flow(&self) -> Vec<(char, usize)> {
        let mut hay: Vec<(char, usize)> = Vec::new();
        for (i, (c, _)) in self.chars.iter().enumerate() {
            let c = if c.is_whitespace() { ' ' } else { *c };
            if c == '\0' || c == '\u{FFFE}' || c == ' ' && hay.last().is_some_and(|h| h.0 == ' ') {
                continue;
            }
            hay.push((c, i));
        }
        hay
    }
    /// One box for each line that part of the flow touches, and the words around it.
    pub fn place(&self, hay: &[(char, usize)], r: std::ops::Range<usize>) -> (Vec<Area>, String) {
        let mut areas: Vec<Area> = vec![];
        for (c, k) in &hay[r.clone()] {
            if *c == ' ' {
                continue;
            }
            let a = self.chars[*k].1;
            match areas.last_mut() {
                // Text from right to left continues on the other side.
                Some(l) if (l.y - a.y).abs() < l.h * 0.6 && (a.x >= l.x - 1.0 || (l.x - a.right()).abs() < l.h) => {
                    *l = union(l, &a)
                }
                _ => areas.push(a),
            }
        }
        let ctx: String = hay[r.start.saturating_sub(24)..(r.end + 24).min(hay.len())]
            .iter()
            .map(|h| {
                let c = self.chars[h.1].0;
                if c.is_whitespace() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        (areas, ctx.trim().to_owned())
    }
    /// Occurrences as one box per line touched.
    pub fn find(&self, needle: &str, case: bool, whole: bool) -> Vec<(Vec<Area>, String)> {
        let fold = |c: char| if case { c } else { c.to_lowercase().next().unwrap_or(c) };
        let hay: Vec<(char, usize)> = self.flow().into_iter().map(|(c, i)| (fold(c), i)).collect();
        let n: Vec<char> = needle
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .map(fold)
            .collect();
        let mut out = vec![];
        if n.is_empty() {
            return out;
        }
        let mut i = 0;
        while i + n.len() <= hay.len() {
            let hit = hay[i..i + n.len()].iter().zip(&n).all(|(a, b)| a.0 == *b);
            let edge = |k: Option<&(char, usize)>| k.is_none_or(|c| !c.0.is_alphanumeric());
            if hit && (!whole || edge(i.checked_sub(1).and_then(|k| hay.get(k))) && edge(hay.get(i + n.len()))) {
                out.push(self.place(&hay, i..i + n.len()));
                i += n.len();
            } else {
                i += 1;
            }
        }
        out
    }
}
pub fn union(a: &Area, b: &Area) -> Area {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Area {
        x,
        y,
        w: a.right().max(b.right()) - x,
        h: a.bottom().max(b.bottom()) - y,
    }
}
