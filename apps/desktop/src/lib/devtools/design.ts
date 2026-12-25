/** Pure offline helpers for Design & Web Helpers: Color conversion/OKLCH/palettes, alpha WCAG contrast, multi-stop gradients, CSS units and CSS sanitization. */

export interface RgbaColor {
  r: number; // 0..255
  g: number; // 0..255
  b: number; // 0..255
  a: number; // 0..1
}

export interface HslColor {
  h: number; // 0..360
  s: number; // 0..100
  l: number; // 0..100
  a: number;
}

export interface OklchColor {
  l: number; // 0..1
  c: number; // ~0..0.4
  h: number; // 0..360
  a: number;
  inGamut: boolean;
}

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

export function parseAnyColor(raw: string): RgbaColor | null {
  const s = raw.trim().toLowerCase();
  if (!s) return null;

  // Hex (#rgb, #rgba, #rrggbb, #rrggbbaa)
  const hex = s.startsWith('#') ? s.slice(1) : s;
  if (/^[0-9a-f]{3,4}$/.test(hex)) {
    const r = parseInt(hex[0]! + hex[0]!, 16);
    const g = parseInt(hex[1]! + hex[1]!, 16);
    const b = parseInt(hex[2]! + hex[2]!, 16);
    const a = hex.length === 4 ? parseInt(hex[3]! + hex[3]!, 16) / 255 : 1;
    return { r, g, b, a };
  }
  if (/^[0-9a-f]{6}$|^[0-9a-f]{8}$/.test(hex)) {
    const r = parseInt(hex.slice(0, 2), 16);
    const g = parseInt(hex.slice(2, 4), 16);
    const b = parseInt(hex.slice(4, 6), 16);
    const a = hex.length === 8 ? parseInt(hex.slice(6, 8), 16) / 255 : 1;
    return { r, g, b, a };
  }

  // rgb(...) / rgba(...)
  const rgbMatch = /^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/.exec(s);
  if (rgbMatch) {
    const r = clamp(Number(rgbMatch[1]), 0, 255);
    const g = clamp(Number(rgbMatch[2]), 0, 255);
    const b = clamp(Number(rgbMatch[3]), 0, 255);
    const aRaw = rgbMatch[4];
    const a = aRaw === undefined ? 1 : aRaw.endsWith('%') ? clamp(parseFloat(aRaw) / 100, 0, 1) : clamp(Number(aRaw), 0, 1);
    return { r, g, b, a };
  }

  // hsl(...) / hsla(...)
  const hslMatch = /^hsla?\(\s*([-\d.]+)(?:deg)?\s*[,\s]\s*([\d.]+)%\s*[,\s]\s*([\d.]+)%(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/.exec(s);
  if (hslMatch) {
    const h = ((Number(hslMatch[1]) % 360) + 360) % 360;
    const sat = clamp(Number(hslMatch[2]), 0, 100) / 100;
    const lit = clamp(Number(hslMatch[3]), 0, 100) / 100;
    const aRaw = hslMatch[4];
    const a = aRaw === undefined ? 1 : aRaw.endsWith('%') ? clamp(parseFloat(aRaw) / 100, 0, 1) : clamp(Number(aRaw), 0, 1);
    return hslToRgba({ h, s: sat * 100, l: lit * 100, a });
  }

  if (s === 'black') return { r: 0, g: 0, b: 0, a: 1 };
  if (s === 'white') return { r: 255, g: 255, b: 255, a: 1 };
  if (s === 'transparent') return { r: 0, g: 0, b: 0, a: 0 };
  return null;
}

export function rgbaToHex(c: RgbaColor, includeAlpha = false): string {
  const to2 = (n: number) =>
    Math.round(clamp(n, 0, 255))
      .toString(16)
      .padStart(2, '0');
  const base = `#${to2(c.r)}${to2(c.g)}${to2(c.b)}`;
  return includeAlpha && c.a < 1 ? `${base}${to2(c.a * 255)}` : base;
}

export function rgbaToHsl(c: RgbaColor): HslColor {
  const r = clamp(c.r, 0, 255) / 255;
  const g = clamp(c.g, 0, 255) / 255;
  const b = clamp(c.b, 0, 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (d !== 0) {
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case r:
        h = (g - b) / d + (g < b ? 6 : 0);
        break;
      case g:
        h = (b - r) / d + 2;
        break;
      default:
        h = (r - g) / d + 4;
    }
    h *= 60;
  }
  return { h, s: s * 100, l: l * 100, a: c.a };
}

export function hslToRgba(hsl: HslColor): RgbaColor {
  const h = ((hsl.h % 360) + 360) % 360;
  const s = clamp(hsl.s, 0, 100) / 100;
  const l = clamp(hsl.l, 0, 100) / 100;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  let r1 = 0;
  let g1 = 0;
  let b1 = 0;
  if (h < 60) [r1, g1, b1] = [c, x, 0];
  else if (h < 120) [r1, g1, b1] = [x, c, 0];
  else if (h < 180) [r1, g1, b1] = [0, c, x];
  else if (h < 240) [r1, g1, b1] = [0, x, c];
  else if (h < 300) [r1, g1, b1] = [x, 0, c];
  else [r1, g1, b1] = [c, 0, x];
  return { r: (r1 + m) * 255, g: (g1 + m) * 255, b: (b1 + m) * 255, a: clamp(hsl.a, 0, 1) };
}

function srgbToLinear(u: number): number {
  return u <= 0.04045 ? u / 12.92 : Math.pow((u + 0.055) / 1.055, 2.4);
}

export function rgbaToOklch(c: RgbaColor): OklchColor {
  const lr = srgbToLinear(clamp(c.r, 0, 255) / 255);
  const lg = srgbToLinear(clamp(c.g, 0, 255) / 255);
  const lb = srgbToLinear(clamp(c.b, 0, 255) / 255);
  const l_ = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m_ = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s_ = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  const L = 0.2104542553 * l_ + 0.793617785 * m_ - 0.0040720468 * s_;
  const a = 1.9779984951 * l_ - 2.428592205 * m_ + 0.4505937099 * s_;
  const b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.808675766 * s_;
  const C = Math.hypot(a, b);
  let H = (Math.atan2(b, a) * 180) / Math.PI;
  if (H < 0) H += 360;
  return { l: L, c: C, h: H, a: c.a, inGamut: true };
}

export function buildPaletteSwatches(base: RgbaColor) {
  const hsl = rgbaToHsl(base);
  const shades = [20, 35, 50, 65, 80, 92].map((l) => rgbaToHex(hslToRgba({ ...hsl, l })));
  const analogous = [-30, 0, 30].map((d) => rgbaToHex(hslToRgba({ ...hsl, h: hsl.h + d })));
  const complementary = [rgbaToHex(base), rgbaToHex(hslToRgba({ ...hsl, h: hsl.h + 180 }))];
  return { shades, analogous, complementary };
}

export function paletteToCssVars(name: string, shades: readonly string[]): string {
  const prefix = name.toLowerCase().replace(/[^a-z0-9-]+/g, '-') || 'brand';
  return [':root {', ...shades.map((hex, i) => `  --${prefix}-${(i + 1) * 100}: ${hex};`), '}'].join('\n');
}

/* ─────────────────────────── Alpha-aware WCAG contrast ─────────────────────────── */

export function compositeOver(top: RgbaColor, bottom: RgbaColor): RgbaColor {
  const a = top.a + bottom.a * (1 - top.a);
  if (a === 0) return { r: 0, g: 0, b: 0, a: 0 };
  return {
    r: (top.r * top.a + bottom.r * bottom.a * (1 - top.a)) / a,
    g: (top.g * top.a + bottom.g * bottom.a * (1 - top.a)) / a,
    b: (top.b * top.a + bottom.b * bottom.a * (1 - top.a)) / a,
    a,
  };
}

function luminance(c: RgbaColor): number {
  return (
    0.2126 * srgbToLinear(clamp(c.r, 0, 255) / 255) +
    0.7152 * srgbToLinear(clamp(c.g, 0, 255) / 255) +
    0.0722 * srgbToLinear(clamp(c.b, 0, 255) / 255)
  );
}

export interface AlphaContrastResult {
  rawRatio: number;
  displayRatio: string;
  aaNormal: boolean;
  aaLarge: boolean;
  aaaNormal: boolean;
  aaaLarge: boolean;
  effectiveFg: string;
  effectiveBg: string;
  usedBackdrop: boolean;
  suggestion: string | null;
}

/** Evaluates contrast using unrounded resolved opaque colours so rounding never flips a fail into a pass. */
export function evaluateContrastAlpha(fgRaw: string, bgRaw: string, backdropRaw = '#ffffff'): AlphaContrastResult | null {
  const fg = parseAnyColor(fgRaw);
  const bg = parseAnyColor(bgRaw);
  const backdrop = parseAnyColor(backdropRaw);
  if (!fg || !bg || !backdrop) return null;

  const opaqueBg = bg.a < 1 ? compositeOver(bg, backdrop) : bg;
  const opaqueFg = fg.a < 1 ? compositeOver(fg, opaqueBg) : fg;
  const l1 = Math.max(luminance(opaqueFg), luminance(opaqueBg));
  const l2 = Math.min(luminance(opaqueFg), luminance(opaqueBg));
  const rawRatio = (l1 + 0.05) / (l2 + 0.05);

  let suggestion: string | null = null;
  if (rawRatio < 4.5) {
    const bgLum = luminance(opaqueBg);
    const hsl = rgbaToHsl(opaqueFg);
    const step = bgLum > 0.5 ? -3 : 3;
    for (let l = hsl.l; l >= 0 && l <= 100; l += step) {
      const cand = hslToRgba({ ...hsl, l, a: 1 });
      const cl1 = Math.max(luminance(cand), bgLum);
      const cl2 = Math.min(luminance(cand), bgLum);
      if ((cl1 + 0.05) / (cl2 + 0.05) >= 4.5) {
        suggestion = rgbaToHex(cand);
        break;
      }
    }
    if (!suggestion) suggestion = bgLum > 0.5 ? '#000000' : '#ffffff';
  }

  return {
    rawRatio,
    displayRatio: rawRatio.toFixed(2),
    aaNormal: rawRatio >= 4.5,
    aaLarge: rawRatio >= 3.0,
    aaaNormal: rawRatio >= 7.0,
    aaaLarge: rawRatio >= 4.5,
    effectiveFg: rgbaToHex(opaqueFg),
    effectiveBg: rgbaToHex(opaqueBg),
    usedBackdrop: bg.a < 1 || fg.a < 1,
    suggestion,
  };
}

/* ─────────────────────────── Multi-stop gradients ─────────────────────────── */

export type GradientKind = 'linear' | 'radial' | 'conic';

export interface MultiGradientStop {
  id: number;
  color: string;
  position: number;
  opacity: number;
}

export function buildMultiStopGradient(kind: GradientKind, angle: number, stops: readonly MultiGradientStop[]): string {
  const rendered = [...stops]
    .sort((a, b) => a.position - b.position)
    .map((s) => {
      const c = parseAnyColor(s.color) ?? { r: 13, g: 92, b: 54, a: 1 };
      const alpha = clamp(s.opacity, 0, 1) * c.a;
      const colorText =
        alpha < 1 ? `rgba(${Math.round(c.r)}, ${Math.round(c.g)}, ${Math.round(c.b)}, ${alpha.toFixed(2)})` : rgbaToHex(c);
      const pos = clamp(Math.round(s.position), 0, 100);
      return `${colorText} ${pos}%`;
    })
    .join(', ');
  const deg = Math.round(Number.isFinite(angle) ? angle : 135);
  if (kind === 'radial') return `radial-gradient(circle, ${rendered})`;
  if (kind === 'conic') return `conic-gradient(from ${deg}deg, ${rendered})`;
  return `linear-gradient(${deg}deg, ${rendered})`;
}

/* ─────────────────────────── CSS sanitization ─────────────────────────── */

export interface CssSanitizeResult {
  css: string;
  blockedImports: number;
  blockedRemoteUrls: number;
  blockedExpressions: number;
}

export function sanitizeCssForPreview(raw: string): CssSanitizeResult {
  let blockedImports = 0;
  let blockedRemoteUrls = 0;
  let blockedExpressions = 0;

  let css = raw.slice(0, 64_000).replace(/@import\b[^;]*;?/gi, () => {
    blockedImports += 1;
    return '/* @import blocked */';
  });
  css = css.replace(/url\(\s*(['"]?)([^)]+?)\1\s*\)/gi, (full, _q: string, inner: string) => {
    const val = inner.trim().toLowerCase();
    if (
      /^(?:https?:|\/\/|ftp:|file:|javascript:|vbscript:)/.test(val) ||
      (val.startsWith('data:') && !val.startsWith('data:image/'))
    ) {
      blockedRemoteUrls += 1;
      return 'none';
    }
    return full;
  });
  css = css.replace(/expression\s*\([^)]*\)/gi, () => {
    blockedExpressions += 1;
    return 'none';
  });
  return { css, blockedImports, blockedRemoteUrls, blockedExpressions };
}
