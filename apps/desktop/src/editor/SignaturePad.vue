<script lang="ts">
/** Pure helpers for visual signatures: ink masks become strokes and are kept only in this session. */
export interface PadPoint {
  x: number;
  y: number;
}
export type SignatureKind = 'draw' | 'type' | 'image';
export interface StrokeSet {
  points: PadPoint[];
  breaks: number[];
}
export interface VisualMark {
  points: PadPoint[];
  breaks: number[];
  width: number;
  colour: string;
  rotation: number;
  kind: SignatureKind;
  visual: true;
  label: string;
  image?: string;
}
export interface SavedMark {
  id: string;
  label: string;
  kind: SignatureKind;
  points: PadPoint[];
  breaks: number[];
  width: number;
  colour: string;
  rotation: number;
  text: string;
  style: string;
  bold: boolean;
  italic: boolean;
  paper: number;
  trim: boolean;
  image?: string;
}
const session: SavedMark[] = [];
let nextId = 1;
/** Signatures and initials kept in memory only, until QuireHut closes. */
export function sessionMarks(): SavedMark[] {
  return session.slice();
}
export function clearSessionMarks(): void {
  session.length = 0;
  nextId = 1;
}
export function rememberMark(mark: Omit<SavedMark, 'id'>): SavedMark {
  const saved = { ...mark, id: `mark-${nextId++}` };
  session.push(saved);
  return saved;
}
export function forgetMark(id: string): void {
  const at = session.findIndex((m) => m.id === id);
  if (at >= 0) session.splice(at, 1);
}
export function boundsOf(points: PadPoint[]): { x: number; y: number; w: number; h: number } | null {
  if (!points.length) return null;
  let x0 = Infinity,
    y0 = Infinity,
    x1 = -Infinity,
    y1 = -Infinity;
  for (const p of points) {
    if (!Number.isFinite(p.x) || !Number.isFinite(p.y)) continue;
    x0 = Math.min(x0, p.x);
    y0 = Math.min(y0, p.y);
    x1 = Math.max(x1, p.x);
    y1 = Math.max(y1, p.y);
  }
  if (!Number.isFinite(x0)) return null;
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}
/** Rotates strokes around the middle of their own box, keeping them in proportion. */
export function rotateStrokes(points: PadPoint[], breaks: number[], degree: number): StrokeSet {
  const copy = points.map((p) => ({ ...p }));
  if (!copy.length || !degree || !Number.isFinite(degree)) return { points: copy, breaks: [...breaks] };
  const b = boundsOf(copy);
  if (!b) return { points: copy, breaks: [...breaks] };
  const cx = b.x + b.w / 2,
    cy = b.y + b.h / 2,
    rad = (degree * Math.PI) / 180,
    cos = Math.cos(rad),
    sin = Math.sin(rad);
  return {
    points: copy.map((p) => {
      const dx = p.x - cx,
        dy = p.y - cy;
      return { x: cx + dx * cos - dy * sin, y: cy + dx * sin + dy * cos };
    }),
    breaks: [...breaks],
  };
}
/** Fits strokes into a box with one scale for both sides, optionally turning them first. */
export function fitProportional(
  points: PadPoint[],
  breaks: number[],
  box: { x: number; y: number; w: number; h: number },
  options: { margin?: number; rotation?: number } = {},
): StrokeSet {
  if (!points.length || box.w <= 0 || box.h <= 0) return { points: [], breaks: [] };
  const turned = rotateStrokes(points, breaks, options.rotation ?? 0),
    b = boundsOf(turned.points);
  if (!b) return { points: [], breaks: [] };
  const margin = Math.max(0, options.margin ?? 0),
    roomW = Math.max(0, box.w - margin * 2),
    roomH = Math.max(0, box.h - margin * 2);
  const k = Math.min(roomW / Math.max(b.w, 0.001), roomH / Math.max(b.h, 0.001));
  const ox = box.x + margin + (roomW - b.w * k) / 2 - b.x * k,
    oy = box.y + margin + (roomH - b.h * k) / 2 - b.y * k;
  return {
    points: turned.points.map((p) => ({ x: ox + p.x * k, y: oy + p.y * k })),
    breaks: [...turned.breaks],
  };
}
/** Crops a mask to the pixels that carry ink. */
export function cropMask(mask: Uint8Array, width: number, height: number): { width: number; height: number; mask: Uint8Array } {
  if (width <= 0 || height <= 0 || mask.length < width * height) return { width: 0, height: 0, mask: new Uint8Array() };
  let x0 = width,
    y0 = height,
    x1 = -1,
    y1 = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if ((mask[y * width + x] ?? 0) > 0) {
        if (x < x0) x0 = x;
        if (x > x1) x1 = x;
        if (y < y0) y0 = y;
        if (y > y1) y1 = y;
      }
    }
  }
  if (x1 < x0 || y1 < y0) return { width: 0, height: 0, mask: new Uint8Array() };
  const w = x1 - x0 + 1,
    h = y1 - y0 + 1,
    out = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) {
    out.set(mask.subarray((y + y0) * width + x0, (y + y0) * width + x0 + w), y * w);
  }
  return { width: w, height: h, mask: out };
}
/** Removes light paper from a picture and keeps the ink as a mask, cropped to the ink when asked. */
export function cleanImagePixels(
  data: Uint8ClampedArray,
  width: number,
  height: number,
  options: { paper?: number; trim?: boolean } = {},
): { width: number; height: number; mask: Uint8Array } {
  if (width <= 0 || height <= 0 || data.length < width * height * 4) return { width: 0, height: 0, mask: new Uint8Array() };
  const paper = options.paper ?? 235,
    mask = new Uint8Array(width * height);
  for (let i = 0, n = width * height; i < n; i++) {
    const a = data[i * 4 + 3] ?? 0;
    if (a < 8) continue;
    const r = data[i * 4] ?? 0,
      g = data[i * 4 + 1] ?? 0,
      b = data[i * 4 + 2] ?? 0,
      lum = 0.299 * r + 0.587 * g + 0.114 * b,
      spread = Math.max(r, g, b) - Math.min(r, g, b);
    if (lum >= paper && spread <= 50) continue;
    mask[i] = Math.max(1, Math.min(255, Math.round((255 - lum) * (a / 255))));
  }
  return options.trim === false ? { width, height, mask } : cropMask(mask, width, height);
}
/** Turns a dark-pixel mask into short stroke runs that a PDF polyline can draw. */
export function inkStrokes(
  mask: Uint8Array,
  width: number,
  height: number,
  options: { columns?: number; rows?: number; threshold?: number; minRun?: number } = {},
): StrokeSet {
  if (width <= 0 || height <= 0 || mask.length < width * height) return { points: [], breaks: [] };
  const maxW = Math.max(1, options.columns ?? 120),
    maxH = Math.max(1, options.rows ?? 80),
    scale = Math.min(maxW / width, maxH / height, 1),
    gw = Math.max(1, Math.round(width * scale)),
    gh = Math.max(1, Math.round(height * scale)),
    threshold = options.threshold ?? 48,
    minRun = Math.max(1, options.minRun ?? 1),
    dark = new Uint8Array(gw * gh);
  for (let gy = 0; gy < gh; gy++) {
    const y0 = Math.floor((gy * height) / gh),
      y1 = Math.max(y0 + 1, Math.ceil(((gy + 1) * height) / gh));
    for (let gx = 0; gx < gw; gx++) {
      const x0 = Math.floor((gx * width) / gw),
        x1 = Math.max(x0 + 1, Math.ceil(((gx + 1) * width) / gw));
      let peak = 0;
      for (let y = y0; y < y1 && y < height; y++) {
        for (let x = x0; x < x1 && x < width; x++) {
          const v = mask[y * width + x] ?? 0;
          if (v > peak) peak = v;
        }
      }
      if (peak >= threshold) dark[gy * gw + gx] = 1;
    }
  }
  const sx = width / gw,
    sy = height / gh,
    points: PadPoint[] = [],
    breaks: number[] = [];
  for (let gy = 0; gy < gh; gy++) {
    let gx = 0;
    while (gx < gw) {
      while (gx < gw && !dark[gy * gw + gx]) gx++;
      if (gx >= gw) break;
      const start = gx;
      while (gx < gw && dark[gy * gw + gx]) gx++;
      const end = gx - 1;
      if (end - start + 1 < minRun) continue;
      if (points.length) breaks.push(points.length);
      const y = (gy + 0.5) * sy;
      if (end === start) {
        const cx = (start + 0.5) * sx;
        points.push({ x: cx - sx * 0.25, y }, { x: cx + sx * 0.25, y });
      } else {
        points.push({ x: (start + 0.5) * sx, y }, { x: (end + 0.5) * sx, y });
      }
    }
  }
  return { points, breaks };
}
/**
 * Fills a box with the ink of a mask: runs of ink, row under row, and the width of a round pen that leaves no
 * paper between the rows. Letters drawn this way come out whole, not as stripes.
 */
export function inkFill(
  mask: Uint8Array,
  width: number,
  height: number,
  box: { x: number; y: number; w: number; h: number },
): StrokeSet & { pen: number } {
  const rows = Math.min(height, 160),
    columns = Math.min(width, 900),
    scale = Math.min(columns / width, rows / height),
    pitch = height / Math.max(1, Math.round(height * scale)),
    cell = width / Math.max(1, Math.round(width * scale)),
    // A little wider than the rows are apart, so that they overlap.
    reach = pitch * 0.625,
    made = inkStrokes(mask, width, height, { columns, rows });
  // The round ends of the pen stand out by its reach, so each run is drawn that much shorter.
  for (let i = 0; i + 1 < made.points.length; i += 2) {
    const a = made.points[i]!,
      b = made.points[i + 1]!,
      // One cell alone was given points of its own, inside its edges.
      single = b.x - a.x < cell * 0.75,
      from = single ? (a.x + b.x - cell) / 2 : a.x - cell / 2,
      to = single ? (a.x + b.x + cell) / 2 : b.x + cell / 2,
      mid = (from + to) / 2;
    a.x = Math.min(from + reach, mid - cell * 0.05);
    b.x = Math.max(to - reach, mid + cell * 0.05);
  }
  const fitted = fitProportional(made.points, made.breaks, box),
    before = boundsOf(made.points),
    after = boundsOf(fitted.points),
    k = before && after ? (before.h > 0 ? after.h / before.h : after.w / Math.max(before.w, 0.001)) : 1;
  return { ...fitted, pen: reach * 2 * k };
}
/** SVG path text for a stroke set. */
export function strokePath(points: PadPoint[], breaks: number[]): string {
  const lifted = new Set(breaks);
  return points.map((p, i) => `${i === 0 || lifted.has(i) ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join('');
}
</script>
<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import type { Point } from '@/bindings/Point';
import ColourField from '@/components/ColourField.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';

const emit = defineEmits<{
  close: [];
  done: [
    {
      points: Point[];
      breaks: number[];
      width: number;
      colour: string;
      rotation: number;
      kind: SignatureKind;
      visual: true;
      label: string;
      image?: string;
    },
  ];
}>();
const modes: { value: 'draw' | 'type' | 'image'; label: string }[] = [
    { value: 'draw', label: 'Draw' },
    { value: 'type', label: 'Type' },
    { value: 'image', label: 'Picture' },
  ],
  styles = [
    { id: 'script', label: 'Script', family: "'Snell Roundhand', 'Segoe Script', 'Brush Script MT', cursive" },
    { id: 'serif', label: 'Serif', family: "Georgia, 'Times New Roman', serif" },
    { id: 'sans', label: 'Sans', family: "'Segoe UI', Arial, sans-serif" },
  ],
  W = 560,
  H = 200,
  BOX = { x: 24, y: 20, w: 512, h: 160 };
const mode = ref<SignatureKind>('draw'),
  width = ref(2.5),
  colour = ref('#16325c'),
  rotation = ref(0),
  strokes = ref<PadPoint[][]>([]),
  active = ref<PadPoint[] | null>(null),
  typed = ref<(StrokeSet & { pen: number; image?: string }) | null>(null),
  imageMark = ref<(StrokeSet & { pen: number; image?: string }) | null>(null),
  sourcePixels = ref<{ data: Uint8ClampedArray; width: number; height: number } | null>(null),
  imageName = ref(''),
  typeText = ref(''),
  styleId = ref('script'),
  typeBold = ref(false),
  typeItalic = ref(false),
  paper = ref(235),
  trimPaper = ref(true),
  reused = ref<SavedMark | null>(null),
  saved = ref<SavedMark[]>(sessionMarks()),
  trouble = ref('');
function refreshSaved() {
  saved.value = sessionMarks();
}
const base = computed<{
  points: PadPoint[];
  breaks: number[];
  kind: SignatureKind;
  image?: string;
  label: string;
  /** The pen that fills letters and pictures. A drawn mark takes the width that was chosen. */
  pen?: number;
}>(() => {
  if (reused.value) {
    const r = reused.value;
    const pen = r.kind === 'draw' ? undefined : r.width;
    return { points: r.points, breaks: r.breaks, kind: r.kind, image: r.image, label: r.label, pen };
  }
  if (mode.value === 'draw') {
    const points: PadPoint[] = [],
      breaks: number[] = [];
    for (const s of strokes.value) {
      if (!s.length) continue;
      if (points.length) breaks.push(points.length);
      points.push(...s);
    }
    return { points, breaks, kind: 'draw', label: 'Drawn signature' };
  }
  if (mode.value === 'type') {
    return typed.value
      ? { ...typed.value, kind: 'type', label: typeText.value.trim() || 'Typed signature' }
      : { points: [], breaks: [], kind: 'type', label: 'Typed signature' };
  }
  return imageMark.value
    ? { ...imageMark.value, kind: 'image', label: imageName.value || 'Picture signature' }
    : { points: [], breaks: [], kind: 'image', label: 'Picture signature' };
});
const shown = computed(() => rotateStrokes(base.value.points, base.value.breaks, rotation.value));
const path = computed(() => strokePath(shown.value.points, shown.value.breaks));
const pen = computed(() => base.value.pen ?? width.value);
const canUse = computed(() => shown.value.points.length >= 2);
const canUndo = computed(() => mode.value === 'draw' && !reused.value && strokes.value.length > 0);
const hint = computed(() =>
  mode.value === 'draw' && !shown.value.points.length
    ? 'Draw inside this box with a mouse, pen or finger.'
    : mode.value === 'type' && !typeText.value.trim()
      ? 'Type a name or initials to make a signature.'
      : mode.value === 'image' && !shown.value.points.length
        ? 'Choose a picture of a signature on plain paper.'
        : '',
);
function editedTyped() {
  reused.value = null;
  renderTyped();
}
function pickMode(next: SignatureKind) {
  mode.value = next;
  reused.value = null;
  if (next === 'type' && typeText.value.trim()) renderTyped();
  if (next === 'image' && sourcePixels.value) processImage();
}
function at(e: PointerEvent, el: SVGElement): PadPoint {
  const r = el.getBoundingClientRect(),
    x = ((e.clientX - r.left) * W) / Math.max(r.width, 1),
    y = ((e.clientY - r.top) * H) / Math.max(r.height, 1);
  return { x: Math.min(W, Math.max(0, x)), y: Math.min(H, Math.max(0, y)) };
}
function down(e: PointerEvent) {
  if (mode.value !== 'draw' || (e.button ?? 0) !== 0) return;
  const el = e.currentTarget as SVGElement;
  reused.value = null;
  // A reactive stroke updates the preview while the pen is down, even between frames.
  const stroke = reactive<PadPoint[]>([]);
  strokes.value.push(stroke);
  active.value = stroke;
  const add = (m: PointerEvent) => {
    const p = at(m, el),
      last = stroke.at(-1);
    if (!last || Math.hypot(p.x - last.x, p.y - last.y) > 1.2) stroke.push(p);
  };
  add(e);
  try {
    el.setPointerCapture?.(e.pointerId);
  } catch {
    // A pointer that cannot be captured still draws while it stays over the sheet.
  }
  const move = (m: PointerEvent) => add(m);
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    active.value = null;
    if (stroke.length < 2) strokes.value = strokes.value.filter((s) => s !== stroke);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function undo() {
  if (canUndo.value) strokes.value = strokes.value.slice(0, -1);
}
function clearCurrent() {
  strokes.value = [];
  active.value = null;
  typed.value = null;
  imageMark.value = null;
  sourcePixels.value = null;
  imageName.value = '';
  typeText.value = '';
  reused.value = null;
  trouble.value = '';
}
function pngFromMask(mask: Uint8Array, w: number, h: number): string | undefined {
  try {
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const ctx = c.getContext('2d');
    if (!ctx) return undefined;
    const out = ctx.createImageData(w, h),
      hex = colour.value.replace('#', ''),
      r = parseInt(hex.slice(0, 2), 16) || 0,
      g = parseInt(hex.slice(2, 4), 16) || 0,
      b = parseInt(hex.slice(4, 6), 16) || 0;
    for (let i = 0; i < w * h; i++) {
      const a = mask[i] ?? 0;
      out.data[i * 4] = r;
      out.data[i * 4 + 1] = g;
      out.data[i * 4 + 2] = b;
      out.data[i * 4 + 3] = a;
    }
    ctx.putImageData(out, 0, 0);
    return c.toDataURL('image/png');
  } catch {
    return undefined;
  }
}
function renderTyped() {
  const text = typeText.value.trim().slice(0, 60);
  if (!text) {
    typed.value = null;
    trouble.value = '';
    return;
  }
  try {
    const style = styles.find((s) => s.id === styleId.value) ?? styles[0]!,
      size = Math.max(36, Math.min(120, 1280 / Math.max(6, text.length) / 0.6)),
      c = document.createElement('canvas');
    const ctx = c.getContext('2d', { willReadFrequently: true });
    if (!ctx) {
      typed.value = null;
      trouble.value = 'Type is not available here; draw the signature instead.';
      return;
    }
    const font = `${typeItalic.value ? 'italic ' : ''}${typeBold.value ? '700 ' : '400 '}${size}px ${style.family}`;
    ctx.font = font;
    ctx.direction = 'ltr';
    ctx.textAlign = 'left';
    const bounds = ctx.measureText(text),
      x = Math.ceil(Math.max(0, bounds.actualBoundingBoxLeft)) + 4,
      y = Math.ceil(Math.max(size, bounds.actualBoundingBoxAscent)) + 4;
    c.width = x + Math.ceil(Math.max(bounds.width, bounds.actualBoundingBoxRight)) + 4;
    c.height = y + Math.ceil(Math.max(size * 0.4, bounds.actualBoundingBoxDescent)) + 4;
    // Resizing clears the canvas state, including the measured font.
    ctx.font = font;
    ctx.direction = 'ltr';
    ctx.textAlign = 'left';
    ctx.fillStyle = '#000';
    ctx.textBaseline = 'alphabetic';
    ctx.fillText(text, x, y);
    const data = ctx.getImageData(0, 0, c.width, c.height).data,
      mask = new Uint8Array(c.width * c.height);
    for (let i = 0; i < mask.length; i++) mask[i] = data[i * 4 + 3] ?? 0;
    const cropped = cropMask(mask, c.width, c.height);
    if (!cropped.width || !cropped.height) {
      typed.value = null;
      return;
    }
    const fitted = inkFill(cropped.mask, cropped.width, cropped.height, BOX);
    const image = pngFromMask(cropped.mask, cropped.width, cropped.height);
    typed.value = fitted.points.length ? { ...fitted, ...(image ? { image } : {}) } : null;
    trouble.value = fitted.points.length ? '' : 'That text did not make any ink; try another style.';
  } catch {
    typed.value = null;
    trouble.value = 'Type is not available here; draw the signature instead.';
  }
}
function processImage() {
  const raw = sourcePixels.value;
  if (!raw) {
    imageMark.value = null;
    return;
  }
  const cropped = cleanImagePixels(raw.data, raw.width, raw.height, {
    paper: paper.value,
    trim: trimPaper.value,
  });
  if (!cropped.width || !cropped.height) {
    imageMark.value = null;
    trouble.value = 'No ink was found. Try a lower “Remove paper” value.';
    return;
  }
  const fitted = inkFill(cropped.mask, cropped.width, cropped.height, BOX),
    image = pngFromMask(cropped.mask, cropped.width, cropped.height);
  imageMark.value = fitted.points.length ? { ...fitted, ...(image ? { image } : {}) } : null;
  trouble.value = fitted.points.length ? '' : 'No ink was found in that picture.';
}
async function pickImage(e: Event) {
  const input = e.target as HTMLInputElement,
    file = input.files?.[0];
  if (!file) return;
  reused.value = null;
  trouble.value = '';
  imageName.value = file.name;
  try {
    const url = URL.createObjectURL(file),
      img = new Image();
    await new Promise<void>((resolve, reject) => {
      img.onload = () => resolve();
      img.onerror = () => reject(new Error('picture'));
      img.src = url;
    });
    URL.revokeObjectURL(url);
    const max = 900,
      iw = img.naturalWidth || img.width,
      ih = img.naturalHeight || img.height,
      k = Math.min(1, max / Math.max(iw, ih, 1)),
      w = Math.max(1, Math.round(iw * k)),
      h = Math.max(1, Math.round(ih * k)),
      c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const ctx = c.getContext('2d', { willReadFrequently: true });
    if (!ctx) throw new Error('canvas');
    ctx.drawImage(img, 0, 0, w, h);
    sourcePixels.value = { data: ctx.getImageData(0, 0, w, h).data, width: w, height: h };
    processImage();
  } catch {
    sourcePixels.value = null;
    imageMark.value = null;
    trouble.value = 'That picture could not be read. Choose a PNG, JPEG or WebP picture.';
  }
  input.value = '';
}
watch([paper, trimPaper], () => {
  if (reused.value) return;
  processImage();
});
function remember(label: string) {
  const b = base.value;
  if (b.points.length < 2) return;
  rememberMark({
    label,
    kind: b.kind,
    points: b.points.map((p) => ({ ...p })),
    breaks: [...b.breaks],
    width: pen.value,
    colour: colour.value,
    rotation: rotation.value,
    text: typeText.value,
    style: styleId.value,
    bold: typeBold.value,
    italic: typeItalic.value,
    paper: paper.value,
    trim: trimPaper.value,
    ...(b.image ? { image: b.image } : {}),
  });
  refreshSaved();
}
function reuse(mark: SavedMark) {
  reused.value = mark;
  mode.value = mark.kind;
  if (mark.kind === 'draw') width.value = mark.width;
  colour.value = mark.colour;
  rotation.value = mark.rotation;
  if (mark.kind === 'type') {
    typeText.value = mark.text;
    styleId.value = mark.style;
    typeBold.value = mark.bold;
    typeItalic.value = mark.italic;
  }
  if (mark.kind === 'image') {
    paper.value = mark.paper;
    trimPaper.value = mark.trim;
  }
  trouble.value = '';
}
function removeSaved(id: string) {
  forgetMark(id);
  if (reused.value?.id === id) reused.value = null;
  refreshSaved();
}
function use() {
  const b = base.value,
    out = rotateStrokes(b.points, b.breaks, rotation.value);
  if (out.points.length < 2) return;
  emit('done', {
    points: out.points,
    breaks: out.breaks,
    width: pen.value,
    colour: colour.value,
    rotation: rotation.value,
    kind: b.kind,
    visual: true,
    label: b.label,
    ...(b.image ? { image: b.image } : {}),
  });
}
</script>
<template>
  <ModalDialog title="Visual signature" class="pad" @close="emit('close')">
    <div class="notice">
      <span class="badge">Visual mark</span>
      <p class="muted">
        This draws ink on the page. It is not a certificate signature: it doesn’t prove who signed or protect the document from
        changes.
      </p>
    </div>
    <SegmentedControl :model-value="mode" label="Signature method" :options="modes" @update:model-value="pickMode" />
    <div class="sheet-wrap">
      <svg
        class="sheet"
        viewBox="0 0 560 200"
        preserveAspectRatio="xMidYMid meet"
        role="img"
        aria-label="Visual signature preview"
        @pointerdown="down"
      >
        <line x1="24" y1="170" x2="536" y2="170" stroke="#c9d3ce" stroke-width="1" />
        <path
          v-if="shown.points.length"
          :d="path"
          :stroke="colour"
          :stroke-width="pen"
          fill="none"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
      <p v-if="hint" class="empty muted">{{ hint }}</p>
      <p v-if="reused" class="reuse-note muted">Using “{{ reused.label }}” from this session.</p>
    </div>
    <template v-if="mode === 'draw'">
      <div class="row">
        <button type="button" class="btn quiet" :disabled="!canUndo" @click="undo">Undo last stroke</button>
        <button type="button" class="btn quiet" :disabled="!shown.points.length" @click="clearCurrent">Clear</button>
      </div>
    </template>
    <template v-else-if="mode === 'type'">
      <label class="field"
        ><span class="label">Name or initials</span
        ><input
          v-model="typeText"
          class="input"
          aria-label="Signature text"
          maxlength="60"
          placeholder="Type your name or initials"
          @input="editedTyped"
      /></label>
      <div class="two">
        <label class="field"
          ><span class="label">Letter style</span
          ><select v-model="styleId" class="input" aria-label="Letter style" @change="editedTyped">
            <option v-for="s in styles" :key="s.id" :value="s.id">{{ s.label }}</option>
          </select></label
        >
        <div class="checks">
          <label><input v-model="typeBold" type="checkbox" @change="editedTyped" /> Bold</label>
          <label><input v-model="typeItalic" type="checkbox" @change="editedTyped" /> Italic</label>
        </div>
      </div>
      <p
        v-if="!shown.points.length && typeText.trim()"
        class="muted typed-preview"
        :style="{ fontFamily: styles.find((s) => s.id === styleId)?.family }"
      >
        {{ typeText }}
      </p>
    </template>
    <template v-else>
      <label class="field"
        ><span class="label">Picture of a signature</span
        ><input type="file" accept="image/png,image/jpeg,image/webp" aria-label="Choose a signature picture" @change="pickImage"
      /></label>
      <SliderField v-model="paper" label="Remove paper" :min="160" :max="254" :step="1" />
      <label class="check"><input v-model="trimPaper" type="checkbox" /> Crop to the ink</label>
    </template>
    <div class="two">
      <SliderField v-if="mode === 'draw'" v-model="width" label="Stroke width" :min="1" :max="10" :step="0.5" unit=" px" />
      <SliderField v-model="rotation" label="Rotation" :min="-45" :max="45" :step="1" unit="°" />
    </div>
    <ColourField v-model="colour" label="Ink colour" />
    <p v-if="trouble" class="muted bad" role="alert">{{ trouble }}</p>
    <section class="saved">
      <h3>Reuse this session</h3>
      <div class="row">
        <button type="button" class="btn quiet" :disabled="!canUse" @click="remember('Initials')">Keep initials</button>
        <button type="button" class="btn quiet" :disabled="!canUse" @click="remember('Signature')">Keep signature</button>
      </div>
      <ul v-if="saved.length" class="saved-list">
        <li v-for="m in saved" :key="m.id">
          <span class="grow clip">{{ m.label }}</span>
          <button type="button" class="link" @click="reuse(m)">Use</button>
          <button type="button" class="link" :aria-label="`Remove ${m.label}`" @click="removeSaved(m.id)">Remove</button>
        </li>
      </ul>
      <p class="hint">Kept only until you close QuireHut. Nothing is saved to disk.</p>
    </section>
    <div class="actions">
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button type="button" class="btn primary" :disabled="!canUse" @click="use">Use signature</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.pad :deep(.dialog) {
  width: 600px;
}
.notice {
  display: grid;
  gap: 4px;
}
.notice p {
  margin: 0;
}
.badge {
  justify-self: start;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--warn-tint);
  color: var(--warn);
  font-size: 12px;
  font-weight: 600;
}
.sheet-wrap {
  position: relative;
}
.sheet {
  display: block;
  width: 100%;
  aspect-ratio: 560 / 200;
  background: #fff;
  border-radius: var(--r);
  border: 1px solid var(--line-strong);
  touch-action: none;
  cursor: crosshair;
}
.empty,
.reuse-note {
  position: absolute;
  left: 16px;
  right: 16px;
  bottom: 10px;
  margin: 0;
  pointer-events: none;
  font-size: 12.5px;
}
.reuse-note {
  top: 10px;
  bottom: auto;
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
  align-items: end;
}
.checks {
  display: flex;
  gap: 14px;
  padding-bottom: 6px;
}
.check {
  display: flex;
  gap: 6px;
  align-items: center;
}
.saved {
  display: grid;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
}
.saved h3 {
  margin: 0;
}
.saved-list {
  display: grid;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.saved-list li {
  display: flex;
  gap: 10px;
  align-items: center;
}
.typed-preview {
  margin: 0;
  font-size: 26px;
}
</style>
