/** The image studio's settings and how they become ordered operations. Pure, so it can be tested. */
import type { Adjust } from '@/bindings/Adjust';
import type { Anchor } from '@/bindings/Anchor';
import type { Area } from '@/bindings/Area';
import type { MaskEdge } from '@/bindings/MaskEdge';
import type { MaskStroke } from '@/bindings/MaskStroke';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { MetadataPolicy } from '@/bindings/MetadataPolicy';
import type { ObscureMode } from '@/bindings/ObscureMode';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import type { ResizeMode } from '@/bindings/ResizeMode';
import type { ScanLook } from '@/bindings/ScanLook';
import type { ShapeKind } from '@/bindings/ShapeKind';

export type Panel = 'page' | 'resize' | 'crop' | 'cutout' | 'rotate' | 'adjust' | 'mark' | 'export';
export type SizeUnit = 'px' | '%' | 'mm' | 'cm' | 'in';
export interface Label {
  text: string;
  x: number;
  y: number;
  size: number;
  colour: string;
  opacity: number;
  angle: number;
  tile: boolean;
  bold: boolean;
}
/** Points are fractions of the picture; the width is a fraction of its shorter side. */
export interface Shape {
  kind: ShapeKind;
  points: Point[];
  colour: string;
  width: number;
  fill: string | null;
  opacity: number;
}
/** Another picture laid over this one. Centre and width are fractions of the picture. */
export interface Logo {
  file: OpenedFile;
  x: number;
  y: number;
  width: number;
  opacity: number;
  angle: number;
  tile: boolean;
}
/** Separating the subject. Strokes are fractions of the upright original. */
export interface Cutout {
  strokes: MaskStroke[];
  edge: Required<MaskEdge>;
  /** A wall of one colour behind the subject; null finds the subject with the model. */
  wall: { colour: string | null; reach: number; spill: number } | null;
  fill: 'clear' | 'colour' | 'gradient' | 'blur' | 'picture';
  colour: string;
  /** Second colour and direction of a gradient. */
  second: string;
  angle: number;
  blur: number;
  picture: OpenedFile | null;
}
export interface Studio {
  /** Which page of a file with several, from 0. */
  page: number;
  cutout: Cutout | null;
  logo: Logo | null;
  turn: number;
  straighten: number;
  flipH: boolean;
  flipV: boolean;
  /** Corners of a photographed sheet, clockwise from the top left. */
  sheet: Point[] | null;
  look: ScanLook;
  crop: Area | null;
  adjust: Required<Adjust>;
  hide: { areas: Area[]; mode: ObscureMode };
  labels: Label[];
  shapes: Shape[];
  /** Pixels; null keeps the size after cropping. */
  size: { w: number; h: number } | null;
  locked: boolean;
  mode: ResizeMode;
  anchor: Anchor;
  upscale: boolean;
  ppi: number | null;
  background: string;
  format: ImageFormat;
  quality: number;
  lossless: boolean;
  limit: number | null;
  policy: MetadataPolicy;
}
export const neutral: Required<Adjust> = {
  exposure: 0,
  brightness: 0,
  contrast: 0,
  saturation: 0,
  vibrance: 0,
  temperature: 0,
  tint: 0,
  black: 0,
  white: 255,
  gamma: 1,
  grayscale: false,
  blur: 0,
  sharpen: 0,
  denoise: 0,
  curve: [],
  curveRed: [],
  curveGreen: [],
  curveBlue: [],
};
export const separate = (wall = false): Cutout => ({
  strokes: [],
  edge: { soft: 50, grow: 0, fine: true, clean: true },
  wall: wall ? { colour: null, reach: 35, spill: 100 } : null,
  fill: 'clear',
  colour: '#ffffff',
  second: '#9fb8c8',
  angle: 90,
  blur: 40,
  picture: null,
});
const own: Partial<Record<string, ImageFormat>> = {
  jpeg: 'jpeg',
  png: 'png',
  webp: 'webp',
  avif: 'avif',
  tiff: 'tiff',
  gif: 'gif',
};
export function fresh(source: string, alpha: boolean): Studio {
  return {
    page: 0,
    cutout: null,
    logo: null,
    turn: 0,
    straighten: 0,
    flipH: false,
    flipV: false,
    sheet: null,
    look: 'keep',
    crop: null,
    adjust: { ...neutral },
    hide: { areas: [], mode: 'opaque' },
    labels: [],
    shapes: [],
    size: null,
    locked: true,
    mode: 'fit',
    anchor: 'centre',
    upscale: true,
    ppi: null,
    background: '#ffffff',
    format: own[source] ?? (alpha ? 'png' : 'jpeg'),
    quality: 90,
    lossless: false,
    limit: null,
    policy: 'remove-personal',
  };
}
export const angle = (s: Studio) => (((s.turn + s.straighten) % 360) + 360) % 360;
/** Size after turning, matching the native calculation exactly. */
export function turned(w: number, h: number, s: Studio): [number, number] {
  const d = angle(s);
  if (d % 180 === 0) return [w, h];
  if (d % 90 === 0) return [h, w];
  const r = (d * Math.PI) / 180,
    sn = Math.abs(Math.sin(r)),
    cs = Math.abs(Math.cos(r));
  return [Math.ceil(w * cs + h * sn - 1e-6), Math.ceil(w * sn + h * cs - 1e-6)];
}
const cross = (a: Point, b: Point, c: Point) => (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
/** Whether four corners, in order, form a shape a sheet of paper can have. */
export const simple = (q: Point[]) => q.length === 4 && q.every((a, i) => cross(a, q[(i + 1) % 4]!, q[(i + 2) % 4]!) > 1e-4);
/** Corners after a quarter turn to the right or a mirror, still clockwise from the top left. */
export const moved: Record<'right' | 'left' | 'h' | 'v', (q: Point[]) => Point[]> = {
  right: ([a, b, c, d]) => [d!, a!, b!, c!].map((p) => ({ x: 1 - p.y, y: p.x })),
  left: ([a, b, c, d]) => [b!, c!, d!, a!].map((p) => ({ x: p.y, y: 1 - p.x })),
  h: ([a, b, c, d]) => [b!, a!, d!, c!].map((p) => ({ x: 1 - p.x, y: p.y })),
  v: ([a, b, c, d]) => [d!, c!, b!, a!].map((p) => ({ x: p.x, y: 1 - p.y })),
};
/** Size once a photographed sheet is straightened. Single precision, like the native calculation. */
export function flat(w: number, h: number, s: Studio): [number, number] {
  const [W, H] = turned(w, h, s),
    q = s.sheet;
  if (!q) return [W, H];
  const f = Math.fround,
    d = (a: Point, b: Point) => f(Math.hypot(f(f(f(a.x) - f(b.x)) * W), f(f(f(a.y) - f(b.y)) * H))),
    r = (a: number, b: number) => Math.max(1, Math.round(Math.max(a, b)));
  return [r(d(q[0]!, q[1]!), d(q[3]!, q[2]!)), r(d(q[0]!, q[3]!), d(q[1]!, q[2]!))];
}
/** Largest upright rectangle of the original shape inside the straightened picture. */
export function inscribed(w: number, h: number, s: Studio): Area | null {
  if (!s.straighten) return null;
  const [W, H] = turned(w, h, s),
    side = s.turn % 180 !== 0,
    a = side ? h : w,
    b = side ? w : h,
    r = (Math.abs(s.straighten) * Math.PI) / 180;
  const k = Math.min(a / (a * Math.cos(r) + b * Math.sin(r)), b / (a * Math.sin(r) + b * Math.cos(r))),
    cw = Math.max(1, Math.floor(a * k) - 2),
    ch = Math.max(1, Math.floor(b * k) - 2);
  return { x: Math.round((W - cw) / 2), y: Math.round((H - ch) / 2), w: cw, h: ch };
}
export function cropped(w: number, h: number, s: Studio): [number, number] {
  return s.crop ? [s.crop.w, s.crop.h] : flat(w, h, s);
}
/** Output size, before the encoder. Mirrors the native plan for each fit. */
export function output(w: number, h: number, s: Studio): [number, number] {
  const [a, b] = cropped(w, h, s);
  if (!s.size) return [a, b];
  const { w: tw, h: th } = s.size;
  // Without enlarging, filling trims to the wanted shape at the size there is.
  if (!s.upscale && s.mode === 'cover') {
    const m = Math.max(tw / a, th / b),
      side = (v: number, whole: number) => Math.min(whole, Math.max(1, Math.round(v / m)));
    return m > 1 ? [side(tw, a), side(th, b)] : [tw, th];
  }
  if (!s.upscale && s.mode === 'stretch') return [Math.min(tw, a), Math.min(th, b)];
  if (s.mode !== 'fit') return [tw, th];
  let k = Math.min(tw / a, th / b);
  if (!s.upscale) k = Math.min(1, k);
  return [Math.max(1, Math.round(a * k)), Math.max(1, Math.round(b * k))];
}
/** Further files the steps need, in the order they are counted. */
export const extras = (s: Studio): OpenedFile[] =>
  [s.cutout?.fill === 'picture' ? s.cutout.picture : null, s.logo?.file ?? null].filter((f) => f !== null);
/** The upright page and its subject, before anything moves. */
export function base(s: Studio): Operation[] {
  const c = s.cutout;
  return [
    ...(s.page ? [{ op: 'pick-page', page: s.page } satisfies Operation] : []),
    { op: 'orient', mode: 'auto' },
    ...(c
      ? [
          {
            op: 'remove-background',
            background: c.fill === 'colour' ? c.colour : undefined,
            strokes: c.strokes,
            edge: c.edge,
            backdrop:
              c.fill === 'gradient'
                ? { kind: 'gradient', from: c.colour, to: c.second, angle: c.angle }
                : c.fill === 'blur'
                  ? { kind: 'blur', amount: c.blur }
                  : undefined,
            wall: c.wall ? { ...c.wall, colour: c.wall.colour ?? undefined } : undefined,
          } satisfies Operation,
        ]
      : []),
  ];
}
const backdrop = (s: Studio): Operation[] =>
  s.cutout?.fill === 'picture' && s.cutout.picture ? [{ op: 'picture-overlay', input: 1, behind: true }] : [];
const logo = (s: Studio): Operation[] => {
  if (!s.logo) return [];
  const { file: _, ...place } = s.logo;
  return [{ op: 'picture-overlay', input: extras(s).length, ...place }];
};
/** The same line as the native one: smooth, and never beyond its points. */
export function bent(p: Point[]): (v: number) => number {
  const rise = p.slice(1).map((q, i) => (q.y - p[i]!.y) / (q.x - p[i]!.x)),
    slope = p.map((_, i) => {
      const a = rise[i - 1],
        b = rise[i];
      if (a === undefined || b === undefined) return a ?? b ?? 0;
      return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
    });
  return (v) => {
    if (!p.length) return v;
    if (v <= p[0]!.x) return p[0]!.y;
    const i = p.findLastIndex((q) => q.x <= v),
      a = p[i]!,
      b = p[i + 1];
    if (!b) return a.y;
    const w = b.x - a.x,
      t = (v - a.x) / w,
      t2 = t * t,
      t3 = t2 * t,
      y =
        (2 * t3 - 3 * t2 + 1) * a.y + (t3 - 2 * t2 + t) * w * slope[i]! + (3 * t2 - 2 * t3) * b.y + (t3 - t2) * w * slope[i + 1]!;
    return Math.min(1, Math.max(0, y));
  };
}
export function geometry(s: Studio): Operation[] {
  const out: Operation[] = base(s),
    d = angle(s);
  if (d) out.push({ op: 'rotate', degrees: d });
  if (s.flipH) out.push({ op: 'flip', axis: 'horizontal' });
  if (s.flipV) out.push({ op: 'flip', axis: 'vertical' });
  return out;
}
export const sheet = (s: Studio): Operation[] => (s.sheet ? [{ op: 'straighten-page', corners: s.sheet }] : []);
export const cleaned = (s: Studio): Operation[] => (s.look === 'keep' ? [] : [{ op: 'clean-page', look: s.look }]);
export const adjusted = (s: Studio): Operation[] => [
  ...cleaned(s),
  ...(JSON.stringify(s.adjust) === JSON.stringify(neutral)
    ? []
    : [{ op: 'adjust', settings: { ...s.adjust } } satisfies Operation]),
];
export function marks(s: Studio): Operation[] {
  const out: Operation[] = backdrop(s);
  if (s.hide.areas.length) out.push({ op: 'obscure', areas: s.hide.areas, mode: s.hide.mode });
  for (const p of s.shapes) out.push({ op: 'shape-overlay', ...p, fill: p.fill ?? undefined });
  out.push(...logo(s));
  for (const l of s.labels) if (l.text.trim()) out.push({ op: 'text-overlay', ...l });
  return out;
}
export function resizing(s: Studio): Operation[] {
  return s.size
    ? [
        {
          op: 'resize',
          width: s.size.w,
          height: s.size.h,
          mode: s.mode,
          anchor: s.anchor,
          background: s.mode === 'pad' ? s.background : undefined,
          neverUpscale: !s.upscale,
        },
      ]
    : [];
}
export const crop = (s: Studio): Operation[] =>
  s.crop ? [{ op: 'crop', x: s.crop.x, y: s.crop.y, width: s.crop.w, height: s.crop.h }] : [];
export function operations(s: Studio): Operation[] {
  return [
    ...geometry(s),
    ...sheet(s),
    ...crop(s),
    ...adjusted(s),
    ...marks(s),
    ...resizing(s),
    ...(s.ppi ? [{ op: 'density', ppi: s.ppi } satisfies Operation] : []),
    { op: 'metadata', policy: s.policy },
    {
      op: 'encode',
      format: s.format,
      background: s.background,
      ...(s.lossless ? { lossless: true } : s.limit ? { maxBytes: s.limit, minQuality: 40 } : { quality: s.quality }),
    },
  ];
}
export const pattern = (s: Studio) => (s.size ? '{stem}-{width}x{height}.{ext}' : '{stem}-edited.{ext}');
export const fromPx = (px: number, u: SizeUnit, ppi: number, whole: number) =>
  u === 'px' ? px : u === '%' ? (px / whole) * 100 : (px / ppi) * { in: 1, cm: 2.54, mm: 25.4 }[u];
export const toPx = (v: number, u: SizeUnit, ppi: number, whole: number) =>
  Math.max(1, Math.round(u === 'px' ? v : u === '%' ? (v / 100) * whole : (v / { in: 1, cm: 2.54, mm: 25.4 }[u]) * ppi));
/** Keeps an area inside the picture, whole pixels only. */
export function clamp(a: Area, W: number, H: number): Area {
  const w = Math.max(1, Math.min(W, Math.round(a.w))),
    h = Math.max(1, Math.min(H, Math.round(a.h)));
  return { x: Math.round(Math.min(W - w, Math.max(0, a.x))), y: Math.round(Math.min(H - h, Math.max(0, a.y))), w, h };
}
