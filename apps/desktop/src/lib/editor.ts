/** State and actions of one open PDF, shared by the page views, rail and inspector. */
import { partsOf, rebuild, type Scan } from './rebuild';
import { computed, reactive, ref, shallowReactive, shallowRef, watch, type ComputedRef, type InjectionKey } from 'vue';
import type { AnnotKind } from '@/bindings/AnnotKind';
import type { Area } from '@/bindings/Area';
import type { FfError } from '@/bindings/FfError';
import type { FieldKind } from '@/bindings/FieldKind';
import type { LengthUnit } from '@/bindings/LengthUnit';
import type { MissingFont } from '@/bindings/MissingFont';
import type { NextPage } from '@/bindings/NextPage';
import type { ObjectRef } from '@/bindings/ObjectRef';
import type { Operation } from '@/bindings/Operation';
import type { PageContent } from '@/bindings/PageContent';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Point } from '@/bindings/Point';
import type { RedactMark } from '@/bindings/RedactMark';
import type { SearchHit } from '@/bindings/SearchHit';
import type { ShapeKind } from '@/bindings/ShapeKind';
import type { TextAlign } from '@/bindings/TextAlign';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextFit } from '@/bindings/TextFit';
import type { Word } from '@/bindings/Word';
import { asError, call } from './bridge';
import { explain, fromPt, note, stem } from './format';
import { follow, known, matches, things as thingsOf, union, type Known } from './objects';
import type { Look } from './richtext';
import { carriedFile } from './navigate';
import { activeId, modeSetters, notify, openTool, report, settings, type Tab } from './store';
import { forget } from './tiles';
import { toolById, type Mode, type Tool } from './tools';

export type AddTool = 'text' | 'picture' | 'signature' | 'link' | ShapeKind;
export type NoteTool = AnnotKind | 'select';
export type EditTool = 'text' | 'arrange' | 'lines';
export type Target = { page: number; type: 'run' | 'annotation'; index: number };
/** The paragraph being typed in, for the panel beside the page. */
export interface TextControl {
  block: TextBlock;
  state: {
    look: Required<Look>;
    align: TextAlign;
    leading: number;
    fit: TextFit;
    dirty: boolean;
    /** Fonts that lack characters of the new text, with what is shown instead. */
    missing: MissingFont[];
    problem: string;
    /** What the text runs over now, in words. */
    meets: string;
    /** Lines without room at the end of the page, also while they go to the next one. */
    over: number;
    /** Where those lines go, once somebody chose it. */
    next: NextPage | null;
    undo: boolean;
    redo: boolean;
    selected: number;
  };
  /** Missing fonts whose replacement nobody has agreed to yet. */
  waiting: ComputedRef<MissingFont[]>;
  set(change: Look): void;
  shape(change: { align?: TextAlign; leading?: number; fit?: TextFit }): void;
  apply(): Promise<boolean>;
  cancel(): void;
  undo(): void;
  redo(): void;
  /** Agrees to the font shown instead of a missing one, or names another. */
  approve(font: string, use?: string): void;
  /** Sends lines without room to the next page, or keeps them here. */
  onward(to: NextPage | null): void;
  /** The number of the page being typed on. */
  page: number;
  /** Picks up the look of the selection for the next text that is chosen. */
  paint(): void;
}
/** Text copied from a paragraph together with its looks. */
export const clip = shallowRef<{ text: string; parts: { text: string; look: Look }[] } | null>(null);
export type Arrange = Omit<Extract<Operation, { op: 'change-objects' }>, 'op' | 'page' | 'items'>;
export interface Selection {
  page: number;
  from: number;
  to: number;
}
/** Something drawn on a page but not yet part of the document. */
export interface Draft {
  page: number;
  area: Area;
  points: Point[];
  breaks: number[];
}

/** Words between two positions, joined with spaces and line breaks. */
export function textOf(words: Word[], from: number, to: number): string {
  const [a, b] = from < to ? [from, to] : [to, from];
  return words.slice(a, b + 1).reduce((s, w, i, l) => s + (i ? (l[i - 1]!.line === w.line ? ' ' : '\n') : '') + w.text, '');
}
/** One box per line, covering the chosen words. */
export function areasOf(words: Word[], from: number, to: number): Area[] {
  const [a, b] = from < to ? [from, to] : [to, from],
    lines = new Map<number, Area>();
  for (const w of words.slice(a, b + 1)) {
    const o = lines.get(w.line);
    if (!o) {
      lines.set(w.line, { ...w.area });
      continue;
    }
    const r = Math.max(o.x + o.w, w.area.x + w.area.w),
      t = Math.max(o.y + o.h, w.area.y + w.area.h);
    o.x = Math.min(o.x, w.area.x);
    o.y = Math.min(o.y, w.area.y);
    o.w = r - o.x;
    o.h = t - o.y;
  }
  return [...lines.values()];
}
/** The word under a point, or the closest one on the same height. */
export function wordAt(words: Word[], x: number, y: number, near = false): number {
  let best = -1,
    far = Infinity;
  words.forEach((w, i) => {
    const { x: l, y: t, w: W, h: H } = w.area,
      dx = x < l ? l - x : x > l + W ? x - l - W : 0,
      dy = y < t ? t - y : y > t + H ? y - t - H : 0,
      d = dx + dy * 4;
    if (d < far && (near || d < 3)) {
      far = d;
      best = i;
    }
  });
  return best;
}
/** Compact page expression such as 1-3, 7 from zero-based numbers. */
export function ranges(pages: Iterable<number>): string {
  const s = [...pages].sort((a, b) => a - b),
    out: string[] = [];
  for (let i = 0; i < s.length; i++) {
    const a = s[i]!;
    while (s[i + 1] === s[i]! + 1) i++;
    out.push(a === s[i] ? `${a + 1}` : `${a + 1}-${s[i]! + 1}`);
  }
  return out.join(', ');
}
/** New page order after moving some pages before a position. */
export function moved(count: number, pages: Set<number>, before: number): number[] {
  const all = Array.from({ length: count }, (_, i) => i),
    rest = all.filter((i) => !pages.has(i)),
    at = rest.filter((i) => i < before).length;
  return [...rest.slice(0, at), ...all.filter((i) => pages.has(i)), ...rest.slice(at)];
}

/** One spoken sentence and its place in a block of text. */
export interface Sentence {
  text: string;
  from: number;
  to: number;
}
const SPOKEN = 280,
  short = new Set(['mr', 'mrs', 'ms', 'dr', 'prof', 'sr', 'jr', 'st', 'vs', 'etc', 'no', 'fig', 'eq', 'vol', 'ch', 'pp']);
/** Sentences of a block, keeping where each begins and ends so its place can be shown. */
export function splitSentences(text: string): Sentence[] {
  const out: Sentence[] = [];
  const add = (from: number, to: number) => {
    let a = from,
      b = Math.min(text.length, to);
    while (a < b && /\s/.test(text[a]!)) a++;
    while (b > a && /\s/.test(text[b - 1]!)) b--;
    while (b - a > SPOKEN) {
      let cut = a + SPOKEN;
      while (cut > a && !/\s/.test(text[cut]!)) cut--;
      if (cut === a) cut = Math.min(b, a + SPOKEN);
      let end = cut;
      while (end > a && /\s/.test(text[end - 1]!)) end--;
      if (end > a) out.push({ text: text.slice(a, end), from: a, to: end });
      a = cut;
      while (a < b && /\s/.test(text[a]!)) a++;
    }
    if (b > a) out.push({ text: text.slice(a, b), from: a, to: b });
  };
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i]!;
    if (ch === '\n') {
      add(start, i);
      start = i + 1;
      continue;
    }
    if (!'.!?…'.includes(ch)) continue;
    if (ch === '.') {
      const word = /([a-z][a-z.]*)$/i.exec(text.slice(0, i))?.[1]?.toLowerCase().replace(/\.+$/, '');
      if (word && (short.has(word) || /^[a-z]$/.test(word))) continue;
    }
    let j = i + 1;
    while (j < text.length && '.!?…'.includes(text[j]!)) j++;
    while (j < text.length && '"\'”’)]'.includes(text[j]!)) j++;
    if (j < text.length && !/\s/.test(text[j]!)) continue;
    add(start, j);
    i = j - 1;
    start = j;
  }
  add(start, text.length);
  return out;
}
/** The part of a paragraph's box where a sentence sits, from its place among the lines. */
export function sentenceArea(block: Pick<TextBlock, 'area' | 'lines' | 'text'>, from: number, to: number): Area {
  const len = Math.max(1, block.text.length),
    lines = Math.max(1, block.lines),
    a = Math.max(0, Math.min(from, to)),
    b = Math.max(a + 1, Math.min(len, Math.max(from, to))),
    first = Math.min(lines - 1, Math.floor((a / len) * lines)),
    last = Math.min(lines - 1, Math.max(first, Math.floor(((b - 1) / len) * lines))),
    line = block.area.h / lines;
  return { x: block.area.x, y: block.area.y + first * line, w: block.area.w, h: (last - first + 1) * line };
}
const rowSort = <T extends { area: Area }>(blocks: T[]): T[] => {
  const byY = [...blocks].sort((a, b) => a.area.y - b.area.y || a.area.x - b.area.x),
    rows: T[][] = [];
  for (const b of byY) {
    const row = rows.at(-1),
      same =
        row &&
        row.some((x) => {
          const top = Math.max(x.area.y, b.area.y),
            bottom = Math.min(x.area.y + x.area.h, b.area.y + b.area.h);
          return bottom - top > Math.min(x.area.h, b.area.h) * 0.5;
        });
    if (same) row.push(b);
    else rows.push([b]);
  }
  return rows.flatMap((r) => r.sort((a, b) => a.area.x - b.area.x));
};
/** Paragraphs of a page in the order a person reads them: columns left to right, then top to bottom. */
export function readingOrderBlocks<T extends { area: Area }>(blocks: T[]): T[] {
  if (blocks.length < 2) return [...blocks];
  const edges = [...new Set(blocks.flatMap((b) => [b.area.x, b.area.x + b.area.w]))].sort((a, b) => a - b);
  for (let i = 1; i < edges.length; i++) {
    const cut = (edges[i - 1]! + edges[i]!) / 2,
      left = blocks.filter((b) => b.area.x + b.area.w <= cut),
      right = blocks.filter((b) => b.area.x >= cut),
      span = blocks.filter((b) => !left.includes(b) && !right.includes(b));
    if (!left.length || !right.length) continue;
    const leftEdge = Math.max(...left.map((b) => b.area.x + b.area.w)),
      rightEdge = Math.min(...right.map((b) => b.area.x));
    if (rightEdge - leftEdge < 6) continue;
    const top = Math.max(Math.min(...left.map((b) => b.area.y)), Math.min(...right.map((b) => b.area.y))),
      bottom = Math.min(Math.max(...left.map((b) => b.area.y + b.area.h)), Math.max(...right.map((b) => b.area.y + b.area.h)));
    if (bottom - top <= 0) continue;
    // A block crossing the gutter must sit fully above or below both columns to keep the columns whole.
    const before = span.filter((b) => b.area.y + b.area.h <= top + 2),
      after = span.filter((b) => b.area.y >= bottom - 2);
    if (before.length + after.length !== span.length) continue;
    return [
      ...readingOrderBlocks(before),
      ...readingOrderBlocks(left),
      ...readingOrderBlocks(right),
      ...readingOrderBlocks(after),
    ];
  }
  return rowSort(blocks);
}
/** Search matches grouped under the page they belong to, with their place in the full list. */
export function groupSearchHits(hits: SearchHit[]): { page: number; items: { index: number; hit: SearchHit }[] }[] {
  const pages = new Map<number, { index: number; hit: SearchHit }[]>();
  hits.forEach((hit, index) => {
    const group = pages.get(hit.page) ?? [];
    group.push({ index, hit });
    pages.set(hit.page, group);
  });
  return [...pages.entries()].sort((a, b) => a[0] - b[0]).map(([page, items]) => ({ page, items }));
}
/** Words whose middle is inside a box, in line order. */
export function wordsInArea(words: Word[], area: Area): Word[] {
  return words
    .filter((w) => {
      const x = w.area.x + w.area.w / 2,
        y = w.area.y + w.area.h / 2;
      return x >= area.x && x <= area.x + area.w && y >= area.y && y <= area.y + area.h;
    })
    .sort((a, b) => a.line - b.line || a.area.x - b.area.x);
}
/** Plain text of the words in a copied area, with lines kept apart. */
export function textInArea(words: Word[], area: Area): string {
  const picked = wordsInArea(words, area);
  return picked.reduce((s, w, i) => (i ? s + (w.line === picked[i - 1]!.line ? ' ' : '\n') : '') + w.text, '');
}
/** A quarter turn folded to 0, 90, 180 or 270 degrees. */
export const normTurn = (degrees: number) => (((Math.round(degrees / 90) * 90) % 360) + 360) % 360;
/** Size on screen after turning a page for reading. */
export function turnSize(width: number, height: number, turn: number): { width: number; height: number } {
  const t = normTurn(turn);
  return t === 90 || t === 270 ? { width: height, height: width } : { width, height };
}
/** A point in the turned page as it is shown, in the page's own units. */
export function toDisplayPoint(x: number, y: number, width: number, height: number, turn: number): Point {
  const t = normTurn(turn);
  if (t === 90) return { x: height - y, y: x };
  if (t === 180) return { x: width - x, y: height - y };
  if (t === 270) return { x: y, y: width - x };
  return { x, y };
}
/** A point on the screen returned to the page's own units after turning it for reading. */
export function fromDisplayPoint(x: number, y: number, width: number, height: number, turn: number): Point {
  const t = normTurn(turn);
  if (t === 90) return { x: y, y: height - x };
  if (t === 180) return { x: width - x, y: height - y };
  if (t === 270) return { x: width - y, y: x };
  return { x, y };
}
/** Places visited while moving around a document, with one current place. */
export interface Trail<T> {
  list: T[];
  at: number;
}
export function trailPush<T>(trail: Trail<T>, item: T, max = 100): Trail<T> {
  const list = [...trail.list.slice(0, trail.at + 1), item];
  if (list.length > max) list.splice(0, list.length - max);
  return { list, at: list.length - 1 };
}
export function trailStep<T>(trail: Trail<T>, by: -1 | 1): { trail: Trail<T>; item: T } | null {
  const at = trail.at + by,
    item = trail.list[at];
  return item === undefined ? null : { trail: { list: trail.list, at }, item };
}

export type ReadingOrder = 'auto' | 'top-bottom';
/** Text blocks in the chosen reading order, with empty blocks left out. */
export function reflowBlocks<T extends { area: Area; text?: string }>(blocks: T[], order: ReadingOrder = 'auto'): T[] {
  const text = blocks.filter((b) => !!b.text?.trim());
  return order === 'top-bottom' ? rowSort(text) : readingOrderBlocks(text);
}
export type ReflowRisk = 'empty' | 'forms' | 'table' | 'columns' | 'formula' | 'overlap';
export interface ReflowBlock {
  area: Area;
  text: string;
  lines?: number;
  spans?: { font?: string; script?: string }[];
}
export interface ReflowPage {
  kind?: PageContent['kind'];
  blocks: ReflowBlock[];
  fields?: { name?: string }[];
}
/** Why a page is not safe to reflow as flowing text; an empty list means it is clear. */
export function reflowRisks(page: ReflowPage): ReflowRisk[] {
  const blocks = page.blocks.filter((b) => b.text.trim()),
    risks: ReflowRisk[] = [];
  if (!blocks.length) risks.push('empty');
  if ((page.fields?.length ?? 0) > 0) risks.push('forms');
  for (let i = 0; i < blocks.length; i++)
    for (let j = i + 1; j < blocks.length; j++) {
      const a = blocks[i]!.area,
        b = blocks[j]!.area,
        w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x),
        h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y),
        small = Math.min(a.w * a.h, b.w * b.h);
      if (w > 0 && h > 0 && small > 0 && (w * h) / small > 0.35) {
        risks.push('overlap');
        i = blocks.length;
        break;
      }
    }
  const edges = [...new Set(blocks.flatMap((b) => [b.area.x, b.area.x + b.area.w]))].sort((a, b) => a - b);
  for (let i = 1; i < edges.length; i++) {
    const cut = (edges[i - 1]! + edges[i]!) / 2,
      left = blocks.filter((b) => b.area.x + b.area.w <= cut),
      right = blocks.filter((b) => b.area.x >= cut),
      span = blocks.filter((b) => !left.includes(b) && !right.includes(b));
    if (!left.length || !right.length) continue;
    const leftEdge = Math.max(...left.map((b) => b.area.x + b.area.w)),
      rightEdge = Math.min(...right.map((b) => b.area.x));
    if (rightEdge - leftEdge < 6) continue;
    const top = Math.max(Math.min(...left.map((b) => b.area.y)), Math.min(...right.map((b) => b.area.y))),
      bottom = Math.min(Math.max(...left.map((b) => b.area.y + b.area.h)), Math.max(...right.map((b) => b.area.y + b.area.h)));
    if (bottom - top <= 0) continue;
    if (span.some((b) => b.area.y + b.area.h > top + 2 && b.area.y < bottom - 2)) {
      risks.push('columns');
      break;
    }
  }
  const cells = blocks.filter((b) => (b.lines ?? 1) <= 2 && b.text.length <= 80);
  if (cells.length >= 4) {
    const rows: ReflowBlock[][] = [];
    for (const b of [...cells].sort((a, z) => a.area.y - z.area.y || a.area.x - z.area.x)) {
      const row = rows.at(-1),
        same =
          row &&
          row.some(
            (x) =>
              Math.min(x.area.y + x.area.h, b.area.y + b.area.h) - Math.max(x.area.y, b.area.y) >
              Math.min(x.area.h, b.area.h) * 0.5,
          );
      if (same) row.push(b);
      else rows.push([b]);
    }
    if (rows.filter((r) => r.length >= 2).length >= 2) risks.push('table');
  }
  const formula = blocks.some(
    (b) =>
      (b.spans ?? []).some((s) => /math|symbol|cmsy|cmmi|cmex|mt.?extra|stix.?math/i.test(s.font ?? '')) ||
      (b.spans ?? []).filter((s) => s.script && s.script !== 'normal').length >= 3,
  );
  if (formula) risks.push('formula');
  return risks;
}
export interface HandoffContext {
  page: number;
  chosen: number[];
  selectedText?: string;
}
/** Page list carried into another tool: chosen pages first, otherwise the current page. */
export function handoffPageList(ctx: HandoffContext): string {
  const sorted = [...new Set(ctx.chosen.filter((n) => Number.isInteger(n) && n >= 0))].sort((a, b) => a - b);
  return sorted.length ? ranges(new Set(sorted)) : String(Math.max(0, Math.floor(ctx.page)) + 1);
}
/** Values another tool can use from the current session: selected pages and current page position. */
export function handoffValues(fields: { key: string; type: string }[], ctx: HandoffContext): Record<string, string | number> {
  const out: Record<string, string | number> = {};
  for (const f of fields) {
    if (f.key === 'pages' && f.type === 'pages') out.pages = handoffPageList(ctx);
    if (f.key === 'page' && f.type === 'number') out.page = Math.max(0, Math.floor(ctx.page)) + 1;
    if (f.key === 'find' && f.type === 'text' && ctx.selectedText?.trim()) out.find = ctx.selectedText.trim();
  }
  return out;
}
/** Describe only the defaults this tool can receive. Selected text stays out of the label. */
export function handoffRequest(tool: Tool, ctx: HandoffContext) {
  const values = handoffValues(tool.view === 'form' ? tool.fields : [], ctx);
  let label = tool.id === 'compress-pdf' ? 'Compress entire PDF' : 'Open with entire PDF';
  if (values.pages) {
    const range = String(values.pages);
    const pages = /^\d+$/.test(range) ? 'page' : 'pages';
    const action = values.find ? 'Use selected words for Find on' : tool.id === 'extract' ? 'Extract' : 'Open with';
    label = `${action} ${pages} ${range}`;
  } else if (values.page) label = `Open with page ${values.page} for the signature`;
  return { label, values };
}
/** Hand over a settled session once. A changed scope needs a fresh choice in Reading tools. */
export async function openPdfTool(ed: Editor, id: string, preview?: ReturnType<typeof handoffRequest>) {
  const tool = toolById(id);
  if (!tool || !(await ed.ready()) || !ed.open.value || activeId.value !== ed.tab.id) return;
  const { values } = handoffRequest(tool, {
    page: ed.current.value,
    chosen: [...ed.chosen.value],
    selectedText: preview ? ed.selected.value?.text : undefined,
  });
  if (
    preview &&
    (preview.values.page !== values.page || preview.values.pages !== values.pages || preview.values.find !== values.find)
  ) {
    notify('The selection changed', 'Check the selection and open the tool again.');
    return;
  }
  openTool(
    id,
    [carriedFile({ handle: ed.id, name: ed.tab.file.name, bytes: ed.tab.session.bytes, info: ed.tab.session.info })],
    values,
    true,
  );
}
/** Scroll position of the other pane, keeping both ends of the two pages in step. */
export function linkedScrollTop(value: number, fromMax: number, toMax: number): number {
  if (toMax <= 0) return 0;
  if (fromMax <= 0) return Math.min(toMax, Math.max(0, value));
  return Math.round(Math.min(1, Math.max(0, value / fromMax)) * toMax);
}
/** A distance in points written in the units chosen in settings. */
export function measureLabel(a: Point, b: Point, unit: LengthUnit): string {
  return `${fromPt(Math.hypot(b.x - a.x, b.y - a.y), unit)} ${unit}`;
}
export interface CalloutPlacement {
  label: Area;
  arrow: [Point, Point];
}
/** A callout box above its target, or below when there is no room, with an arrow to the target. */
export function calloutPlacement(target: Area, pageWidth: number, pageHeight: number): CalloutPlacement {
  const w = Math.min(170, Math.max(80, pageWidth - 8)),
    h = 36,
    above = target.y - h - 16 >= 0,
    x = Math.min(Math.max(4, target.x), Math.max(4, pageWidth - w - 4)),
    y = above ? target.y - h - 16 : Math.max(4, Math.min(pageHeight - h - 4, target.y + target.h + 16)),
    label: Area = { x, y, w, h },
    targetX = Math.min(pageWidth, Math.max(0, target.x + target.w / 2)),
    targetTop = Math.max(0, target.y),
    targetBottom = Math.min(pageHeight, target.y + target.h),
    start = above ? { x: x + w / 2, y: y + h } : { x: x + w / 2, y },
    end = above ? { x: targetX, y: targetTop } : { x: targetX, y: targetBottom };
  return { label, arrow: [start, end] };
}

const pale = '#ffd84d',
  ink = '#1b4f8f';
export type ReviewPlan =
  { tool: 'stamp'; text: string; colour?: string } | { tool: 'callout'; text: string } | { tool: 'measure' };
/** Fixed sizes the engine uses for comments. */
export const NOTE_TEXT = 12,
  NOTE_LINE = 2;
export function createEditor(tab: Extract<Tab, { kind: 'document' }>, first: Mode) {
  const info = computed(() => tab.session.info as PdfInfo & { type: 'pdf' }),
    id = tab.session.session;
  const mode = ref<Mode>(first),
    addTool = ref<AddTool>('text'),
    noteTool = ref<NoteTool>('highlight'),
    formTool = ref<'fill' | FieldKind>('fill'),
    editTool = ref<EditTool>('arrange');
  const style = reactive({
    colour: '#1b4f8f',
    size: 12,
    bold: false,
    width: 2,
    fill: '',
    opacity: 1,
    text: '',
    mark: pale,
    substitute: false,
    push: false,
    ratio: true,
    fit: false,
    everywhere: false,
    snap: true,
    rulers: false,
  });
  /** Things kept together or held still, for as long as the document is open. */
  const groups = shallowReactive(new Map<number, Known[][]>()),
    locks = shallowReactive(new Map<number, Known[]>()),
    /** Where the divider between the original and the edited page stands, from 0 to 1, while they are compared. */
    comparing = ref<number | null>(null),
    guides = reactive(new Map<number, { x: number[]; y: number[] }>()),
    /** The part of a picture that will stay visible. */
    cropping = ref<{ page: number; item: ObjectRef; area: Area; round: boolean } | null>(null);
  /** Fonts whose replacement was agreed to in this document. */
  const approved = reactive(new Set<string>()),
    painter = shallowRef<Look | null>(null);
  const contents = shallowReactive(new Map<number, PageContent>()),
    loading = new Map<number, Promise<PageContent | null>>();
  const current = ref(0),
    busy = ref(false),
    failure = ref<FfError | null>(null);
  const selection = ref<Selection | null>(null),
    picked = ref<Target | null>(null),
    /** Things of the page itself that were chosen to arrange. */
    things = ref<{ page: number; items: ObjectRef[] } | null>(null),
    text = shallowRef<TextControl | null>(null),
    draft = ref<Draft | null>(null),
    /** The page after the one being typed on, as it looks with the lines that go there. */
    onward = shallowRef<{ page: number; n: number; area: Area } | null>(null),
    marks = ref<RedactMark[]>([]),
    hits = ref<SearchHit[]>([]),
    hit = ref(-1),
    entries = reactive<Record<string, string>>({}),
    chosen = ref(new Set<number>()),
    searching = ref(false),
    /** Phrases whose matches were marked; each must be gone afterwards. */
    secrets = ref<string[]>([]),
    /** The next rectangle drawn on a page fills the window. */
    zooming = ref(false),
    /** The part of the page being read aloud, highlighted on the page. */
    speechMark = shallowRef<{ page: number; area: Area; text: string } | null>(null),
    /** Quarter turns shown while reading; they never change the file. */
    turns = reactive(new Map<number, number>()),
    /** Whether the next box drawn on a page is copied as text or a picture. */
    copying = ref(false),
    copyRegion = shallowRef<{ page: number; area: Area } | null>(null),
    /** Removes one drawing at a time where the ink layer allows it. */
    eraser = ref(false),
    /** The next mark drawn on a page is a review stamp, callout or measurement. */
    review = ref<ReviewPlan | null>(null),
    /** Finishes text being typed on a page. */
    pendingText = shallowRef<(() => Promise<boolean>) | null>(null),
    /** Puts what is prepared on a page, but not yet added, into the document. */
    pendingContent = shallowRef<(() => Promise<boolean>) | null>(null),
    /** Words typed into a box that have no place on a page yet, so no saved file would hold them. */
    unplaced = ref<'' | 'text' | 'comment'>(''),
    /** Set while the person is asked what to do with areas marked for redaction. */
    askRedaction = shallowRef<((answer: 'remove' | 'keep' | 'cancel') => void) | null>(null),
    /** Resolution of the pages that redaction rebuilds. */
    redactDpi = ref(200),
    /** Finishes a move that is only shown so far. */
    moving = shallowRef<(() => Promise<boolean>) | null>(null),
    /** A text that should be opened for typing; the page it stands on takes it from here. */
    typeIn = shallowRef<{ page: number; block: TextBlock } | null>(null);
  /** Whether the file on disk is still the one this document was opened from. */
  const source = reactive({ changed: false, missing: false });
  async function checkSource(): Promise<boolean> {
    try {
      const s = await call('sourceState', { session: id });
      source.changed = s.changed;
      source.missing = s.missing;
    } catch {
      // A closed session has nothing left to check.
    }
    return source.changed;
  }
  /** Text found in a scanned page, while its paragraphs are chosen. */
  const scan = ref<Scan | null>(null);
  async function readScan(languages: string[]): Promise<void> {
    if (pendingText.value && !(await pendingText.value())) return;
    const page = current.value;
    busy.value = true;
    failure.value = null;
    try {
      const parts = partsOf(await call('readScan', { session: id, page, languages }));
      scan.value = { page, parts, chosen: [], font: '', weight: 'scan' };
      things.value = null;
    } catch (e) {
      failure.value = asError(e);
    } finally {
      busy.value = false;
    }
  }
  /** Puts real text in place of the chosen parts and stays on what is left. */
  async function rebuildScan(): Promise<void> {
    const s = scan.value;
    if (!s?.chosen.length || !(await edit(rebuild(s)))) return;
    editTool.value = 'text';
    const parts = s.parts.filter((_, i) => !s.chosen.includes(i));
    scan.value = parts.length ? { ...s, parts, chosen: [] } : null;
  }
  /** Opens the chosen paragraphs as one text that flows from each to the next. */
  async function link(): Promise<void> {
    const t = things.value;
    if (!t) return;
    // Read by column: from the left, and from the top within a column.
    const list = t.items
      .filter((i) => i.kind === 'text')
      .sort((a, b) => {
        const beside = a.area.x + a.area.w < b.area.x + 1 || b.area.x + b.area.w < a.area.x + 1;
        return beside ? a.area.x - b.area.x : a.area.y - b.area.y;
      });
    try {
      const block = await call('linked', { session: tab.session.session, page: t.page, blocks: list.map((i) => i.index) });
      typeIn.value = { page: t.page, block };
    } catch (e) {
      failure.value = asError(e);
    }
  }

  function load(page: number): Promise<PageContent | null> {
    const have = contents.get(page);
    if (have) return Promise.resolve(have);
    const same = loading.get(page);
    if (same) return same;
    const mine = read(page).finally(() => {
      if (loading.get(page) === mine) loading.delete(page);
    });
    loading.set(page, mine);
    return mine;
  }
  async function read(page: number): Promise<PageContent | null> {
    const at = tab.session.version;
    try {
      const c = await call('page', { session: id, page });
      if (at === tab.session.version) contents.set(page, c);
      return c;
    } catch (e) {
      failure.value = asError(e);
      return null;
    }
  }
  function took(s: typeof tab.session, pagesMoved: boolean, reset = pagesMoved): void {
    Object.assign(tab.session, s);
    contents.clear();
    loading.clear();
    selection.value = picked.value = draft.value = things.value = cropping.value = null;
    hits.value = [];
    hit.value = -1;
    if (!s.samePages || !s.undo) comparing.value = null;
    if (reset) {
      groups.clear();
      locks.clear();
      guides.clear();
    }
    if (pagesMoved) {
      chosen.value = new Set();
      marks.value = [];
      secrets.value = [];
    }
    current.value = Math.min(current.value, info.value.pages.length - 1);
    forget(id, s.version);
    if (Object.keys(entries).length) void dropLostEntries();
  }
  /** Entries typed for fields that no longer exist would make every later save fail. */
  async function dropLostEntries(): Promise<void> {
    const at = tab.session.version,
      names = new Set<string>();
    for (let page = 0; page < info.value.pages.length; page++) {
      const c = contents.get(page) ?? (await call('page', { session: id, page }).catch(() => null));
      if (!c || at !== tab.session.version) return;
      for (const f of c.fields) names.add(f.name);
    }
    for (const n of Object.keys(entries)) if (!names.has(n)) delete entries[n];
  }
  /** Applies one change; the document stays as it was when the change is refused. */
  async function edit(op: Operation, extras: string[] = []): Promise<boolean> {
    if (busy.value) return false;
    busy.value = true;
    failure.value = null;
    try {
      const n = info.value.pages.length,
        s = await call('edit', { session: id, op, extras });
      const pageOp = /pages|page-box|margins|contents|insert|redact/.test(op.op) || (s.info as PdfInfo).pages.length !== n;
      took(s, pageOp);
      const w = s.warnings.map(note);
      if (w.length) notify(w[0]!, w.slice(1).join('. '));
      return true;
    } catch (e) {
      failure.value = asError(e);
      return false;
    } finally {
      busy.value = false;
    }
  }
  /** Changes the chosen things and keeps them chosen. */
  async function arrange(change: Partial<Arrange>): Promise<boolean> {
    const t = things.value;
    if (!t) return false;
    const from = union(t.items.map((i) => i.area)),
      m = { from, ...change, to: change.to ?? from };
    if (!(await edit({ op: 'change-objects', page: t.page, items: t.items, ...change }))) return false;
    const c = await load(t.page),
      items = c && mode.value === 'edit' && editTool.value === 'arrange' ? follow(t.items, thingsOf(c), m) : [];
    if (items.length) things.value = { page: t.page, items };
    if (items.length === t.items.length && !change.copy) remember(t.page, t.items, items);
    return true;
  }
  const isLocked = (page: number, o: ObjectRef) => !!locks.get(page)?.some((k) => matches(k, o));
  /** A thing together with everything in its group. */
  function whole(page: number, o: ObjectRef): ObjectRef[] {
    const g = groups.get(page)?.find((g) => g.some((k) => matches(k, o))),
      c = contents.get(page);
    if (!g || !c) return [o];
    const all = thingsOf(c).filter((x) => g.some((k) => matches(k, x)));
    return all.length ? all : [o];
  }
  /** Notes the new places of things, so that groups and locks survive the move and its undoing. */
  function remember(page: number, before: ObjectRef[], after: ObjectRef[]): void {
    const lists = [...(groups.get(page) ?? []), locks.get(page) ?? []];
    before.forEach((b, i) => {
      const a = after[i];
      if (!a || a.kind !== b.kind) return;
      for (const k of lists.flat()) if (matches(k, b) && !matches(k, a)) k.areas.push(a.area);
    });
  }
  function group(on: boolean): void {
    const t = things.value;
    if (!t) return;
    const rest = (groups.get(t.page) ?? []).filter((g) => !g.some((k) => t.items.some((o) => matches(k, o))));
    groups.set(t.page, on ? [...rest, t.items.map(known)] : rest);
  }
  function lock(on: boolean): void {
    const t = things.value;
    if (!t) return;
    const rest = (locks.get(t.page) ?? []).filter((k) => !t.items.some((o) => matches(k, o)));
    locks.set(t.page, on ? [...rest, ...t.items.map(known)] : rest);
  }
  /** Gives each chosen thing its own new place, in one step. */
  async function place(to: Area[]): Promise<boolean> {
    const t = things.value;
    if (!t || to.length !== t.items.length) return false;
    const still = t.items.every((o, i) => Math.abs(o.area.x - to[i]!.x) + Math.abs(o.area.y - to[i]!.y) < 0.05);
    if (still) return true;
    if (!(await edit({ op: 'place-objects', page: t.page, items: t.items, to }))) return false;
    const c = await load(t.page);
    if (!c) return true;
    const now = thingsOf(c),
      items = t.items.map((o, i) => now.find((n) => matches({ kind: o.kind, areas: [to[i]!] }, n)));
    const found = items.filter((o): o is ObjectRef => !!o);
    if (found.length === t.items.length) {
      remember(t.page, t.items, found);
      if (mode.value === 'edit' && editTool.value === 'arrange') things.value = { page: t.page, items: found };
    }
    return true;
  }
  async function crop(whole = false): Promise<boolean> {
    const k = cropping.value,
      t = things.value,
      page = k?.page ?? t?.page,
      item = k?.item ?? t?.items[0];
    if (page === undefined || !item) return false;
    const ok = await edit({
      op: 'change-objects',
      page,
      items: [item],
      crop: whole ? { area: null, round: false } : { area: k!.area, round: k!.round },
    });
    if (ok) cropping.value = null;
    return ok;
  }
  async function removeThings(): Promise<boolean> {
    const t = things.value;
    if (t?.items.some((o) => isLocked(t.page, o))) return false;
    return !!t && edit({ op: 'delete-objects', page: t.page, items: t.items });
  }
  async function step(which: 'undo' | 'redo'): Promise<void> {
    // A move that is only shown so far would otherwise land after the step before it was undone.
    if (moving.value && !(await moving.value())) return;
    if (busy.value || !tab.session[which]) return;
    busy.value = true;
    failure.value = null;
    try {
      const n = info.value.pages.length,
        s = await call(which, { session: id }),
        moved = (s.info as PdfInfo).pages.length !== n;
      took(s, true, moved);
    } catch (e) {
      report(e);
    } finally {
      busy.value = false;
    }
  }
  let round = 0;
  /** Reports whether these are still the newest results. */
  async function search(text: string, matchCase: boolean, wholeWord: boolean): Promise<boolean> {
    const mine = ++round;
    if (!text.trim()) {
      hits.value = [];
      hit.value = -1;
      searching.value = false;
      return false;
    }
    searching.value = true;
    try {
      const found = await call('search', { session: id, text, matchCase, wholeWord });
      if (mine !== round) return false;
      hits.value = found;
      const i = hits.value.findIndex((h) => h.page >= current.value);
      hit.value = hits.value.length ? Math.max(0, i) : -1;
      return true;
    } catch (e) {
      if (mine === round) report(e);
      return false;
    } finally {
      if (mine === round) searching.value = false;
    }
  }
  /** Puts everything typed but not yet applied into the document. */
  async function settle(): Promise<boolean> {
    if (pendingText.value && !(await pendingText.value())) return false;
    if (pendingContent.value && !(await pendingContent.value())) return false;
    return applyEntries();
  }
  /**
   * Before the document goes anywhere: everything prepared is in it, and the person has
   * decided about areas that are marked for redaction and still readable.
   */
  async function ready(): Promise<boolean> {
    if (!(await settle())) return false;
    if (unplaced.value) {
      notify(
        `Your typed ${unplaced.value} isn’t on a page yet`,
        'Click the page where it belongs and add it, or clear the box. Then try again.',
        'error',
      );
      return false;
    }
    if (!marks.value.length) return true;
    askRedaction.value?.('cancel');
    const answer = await new Promise<'remove' | 'keep' | 'cancel'>((r) => (askRedaction.value = r));
    askRedaction.value = null;
    if (answer !== 'remove') return answer === 'keep';
    return edit({ op: 'redact', marks: marks.value, dpi: redactDpi.value, colour: '#000000', mustNotContain: secrets.value });
  }
  async function applyEntries(): Promise<boolean> {
    const values = Object.entries(entries).map(([name, value]) => ({ name, value }));
    if (!values.length) return true;
    if (!(await edit({ op: 'fill-form', values }))) return false;
    for (const v of values) delete entries[v.name];
    return true;
  }
  async function save(replace = false): Promise<boolean> {
    if (!(await ready())) return false;
    try {
      const g = await call('pickSave', {
        name: replace ? tab.file.name : tab.session.dirty ? `${stem(tab.file.name)}-edited.pdf` : tab.file.name,
      });
      if (!g) return false;
      busy.value = true;
      const s = await call('saveSession', { session: id, grant: g.grant, replaceOriginal: replace });
      if (s.version !== tab.session.version) took(s, false);
      else Object.assign(tab.session, s);
      notify('Saved', g.name);
      return true;
    } catch (e) {
      const x = asError(e);
      if (x.code === 'destinationExists')
        notify(
          'That is the original file',
          'Choose another name to keep it, or use Replace original from the save menu.',
          'error',
        );
      else {
        const m = explain(x);
        notify(m.title, m.next, 'error');
      }
      return false;
    } finally {
      busy.value = false;
    }
  }
  const selected = computed(() => {
    const s = selection.value,
      c = s && contents.get(s.page);
    return s && c ? { page: s.page, text: textOf(c.words, s.from, s.to), areas: areasOf(c.words, s.from, s.to) } : null;
  });
  watch(mode, (now) => {
    selection.value = picked.value = draft.value = things.value = cropping.value = failure.value = null;
    if (now !== 'view') {
      turns.clear();
      copying.value = false;
      copyRegion.value = null;
    }
    if (now !== 'annotate') {
      eraser.value = false;
      review.value = null;
    }
  });
  watch(editTool, () => {
    painter.value = null;
    picked.value = things.value = cropping.value = failure.value = null;
  });
  watch([addTool, noteTool, formTool], () => {
    draft.value = null;
    review.value = null;
  });
  // Yellow suits a highlight and is unreadable as text or thin lines.
  watch(noteTool, (now) => {
    const thin = now === 'free-text' || now === 'ink';
    if (thin && style.mark === pale) style.mark = ink;
    else if (!thin && style.mark === ink) style.mark = pale;
  });
  // A paragraph that is only open for typing is not a change yet.
  const typed = () => !!pendingText.value && (!text.value || text.value.state.dirty),
    pending = computed(
      () =>
        tab.session.dirty ||
        Object.keys(entries).length > 0 ||
        typed() ||
        !!pendingContent.value ||
        !!unplaced.value ||
        marks.value.length > 0,
    ),
    /** Something on screen that the document itself does not hold yet. */
    pendingInput = () => typed() || !!pendingContent.value || !!unplaced.value || Object.keys(entries).length > 0,
    unfinished = () => pendingInput() || marks.value.length > 0;
  // A decision to keep readable marks applies to that exact selection only.
  let markSet = {};
  watch(
    marks,
    () => {
      markSet = {};
    },
    { deep: true, flush: 'sync' },
  );
  const markedOnly = () => (!pendingInput() && marks.value.length ? markSet : null);
  const author = () => settings.author || 'Reviewer';
  const turnOf = (page: number) => normTurn(turns.get(page) ?? 0);
  const turnPage = (page: number, by: number) => {
    const next = normTurn(turnOf(page) + by);
    if (next) turns.set(page, next);
    else turns.delete(page);
  };
  const turnAll = (by: number) => {
    const count = info.value.pages.length;
    if (!count) return;
    const first = turnOf(0),
      same = info.value.pages.every((_, i) => turnOf(i) === first);
    if (same) {
      const next = normTurn(first + by);
      if (!next) turns.clear();
      else for (let i = 0; i < count; i++) turns.set(i, next);
    } else for (let i = 0; i < count; i++) turnPage(i, by);
  };
  const clearTurns = () => turns.clear();
  const viewSize = (page: number) => {
    const p = info.value.pages[page];
    return p ? turnSize(p.width, p.height, turnOf(page)) : { width: 1, height: 1 };
  };
  modeSetters.set(tab.id, (next) => {
    if (
      next !== 'view' &&
      next !== 'edit' &&
      next !== 'add' &&
      next !== 'annotate' &&
      next !== 'form' &&
      next !== 'redact' &&
      next !== 'pages'
    )
      return Promise.resolve(false);
    return settle().then((ok) => {
      if (!ok) return false;
      mode.value = next;
      tab.mode = next;
      return true;
    });
  });
  return {
    tab,
    id,
    info,
    mode,
    addTool,
    noteTool,
    formTool,
    editTool,
    things,
    text,
    approved,
    painter,
    arrange,
    place,
    groups,
    locks,
    guides,
    comparing,
    typeIn,
    link,
    scan,
    readScan,
    rebuildScan,
    cropping,
    crop,
    isLocked,
    whole,
    group,
    lock,
    removeThings,
    style,
    contents,
    load,
    current,
    busy,
    failure,
    selection,
    selected,
    picked,
    draft,
    onward,
    marks,
    hits,
    hit,
    entries,
    chosen,
    edit,
    step,
    search,
    save,
    applyEntries,
    settle,
    ready,
    unfinished,
    markedOnly,
    pendingContent,
    unplaced,
    askRedaction,
    redactDpi,
    open: ref(true),
    pending,
    pendingText,
    moving,
    searching,
    secrets,
    source,
    checkSource,
    zooming,
    speechMark,
    turns,
    copying,
    copyRegion,
    eraser,
    review,
    turnOf,
    turnPage,
    turnAll,
    clearTurns,
    viewSize,
    author,
    goTo: (p: number, y = 0) => {
      void [p, y];
    },
    reveal: (p: number, y = 0) => {
      void [p, y];
    },
    zoomTo: (p: number, a: Area) => {
      void [p, a];
    },
  };
}
export type Editor = ReturnType<typeof createEditor>;
/** Puts a copy a little below and beside the original. */
export function duplicate(ed: Editor): Promise<boolean> {
  const t = ed.things.value;
  if (!t) return Promise.resolve(false);
  const a = union(t.items.map((i) => i.area));
  return ed.arrange({ copy: true, to: { ...a, x: a.x + 12, y: a.y + 12 } });
}
/** What the print dialog has to know about a file. */
export interface Printable {
  info: { value: PdfInfo };
  tab: { file: OpenedFile; title: string };
  ready(): Promise<boolean>;
}
export const editorKey: InjectionKey<Editor> = Symbol('editor');
