/** An open Markdown document in the page. The text here is ahead: every change is made at once and sent on after it. */
import type { JobInput } from '@/bindings/JobInput';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { MarkdownChange } from '@/bindings/MarkdownChange';
import type { MarkdownFile } from '@/bindings/MarkdownFile';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { MarkdownStage } from '@/bindings/MarkdownStage';
import type { MarkdownStaged } from '@/bindings/MarkdownStaged';
import type { Operation } from '@/bindings/Operation';
import type { Saved } from '@/bindings/Saved';
import type { MarkdownReply } from '@/bindings/MarkdownReply';
import type { MarkdownSaved } from '@/bindings/MarkdownSaved';
import type { MdAsset } from '@/bindings/MdAsset';
import type { MdChange } from '@/bindings/MdChange';
import type { MdCommand } from '@/bindings/MdCommand';
import type { MdCompared } from '@/bindings/MdCompared';
import type { MdDiagnostic } from '@/bindings/MdDiagnostic';
import type { MdEdit } from '@/bindings/MdEdit';
import type { MdFrame } from '@/bindings/MdFrame';
import type { MdHeading } from '@/bindings/MdHeading';
import type { MdMeta } from '@/bindings/MdMeta';
import type { MdPatch } from '@/bindings/MdPatch';
import type { MdPiece } from '@/bindings/MdPiece';
import type { MdState } from '@/bindings/MdState';
import type { MdStep } from '@/bindings/MdStep';
import type { MdWish } from '@/bindings/MdWish';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { ref, shallowRef } from 'vue';
import { call } from '@/lib/bridge';
import { report, settings } from '@/lib/store';
import { Moods } from './paint';
import { Lines, change, moved, type Span, type Touched } from './text';

export const ask = <T>(a: MarkdownAsk): Promise<T> => call('markdown', { ask: a }) as Promise<T>;

export type MdPart = MdFrame['parts'][number];
interface Made {
  edits: MdEdit[];
  back: MdEdit[];
}
interface Waiting {
  step: MdStep;
  /** What it did to the text, one after the other. */
  made: Made[];
}
interface Past {
  made: Made[];
  before: Span;
  after: Span;
}
/** What was typed last, for joining letters into one step. */
interface Typing {
  at: number;
  end: number;
  kind: 'in' | 'out';
  room: boolean;
}
export const keyOf = (p: MdPart): string => `${p[0]}:${p[1]}`;
const PAUSE = 1500;
/** In large documents, group waiting words after this many milliseconds. */
const SLOW = 200;

export class Desk {
  readonly session: string;
  readonly lines: Lines;
  readonly moods: Moods;
  /** Grows with every change of the text, and with every answer about the tree. */
  readonly version = ref(0);
  readonly drawn = ref(0);
  readonly selection = shallowRef<Span>({ start: 0, end: 0 });
  /** Further cursors, apart from the selection. */
  readonly extras = shallowRef<Span[]>([]);
  readonly name = ref('');
  readonly folder = ref<string | null>(null);
  readonly saved = ref(true);
  readonly saving = ref(false);
  readonly state = shallowRef<MdState>(null as never);
  readonly headings = shallowRef<MdHeading[]>([]);
  readonly diagnostics = shallowRef<MdDiagnostic[]>([]);
  readonly meta = shallowRef<MdMeta[]>([]);
  /** What another program did to the file, until a person has answered. */
  readonly outside = ref<MarkdownChange | null>(null);
  /** Changes wait while an older state is fetched. */
  readonly frozen = ref(false);
  readonly undoable = ref(false);
  readonly redoable = ref(false);
  /** Grows when a person allowed a folder or file, so that pictures are asked for again. */
  readonly allowed = ref(0);
  parts: MdPart[] = [];
  readonly pieces = new Map<string, MdPiece>();
  /** Parts by a number that stays while someone writes in them, which their own name does not. */
  readonly lasting = new Map<string, number>();
  private count = 0;
  /** Told about every change of the text; nothing means that all of it is new. */
  readonly heard = new Set<(touched: Touched[] | null) => void>();
  /** Told about every change of the tree. */
  readonly patched = new Set<(p: MdPatch | null) => void>();
  private queue: Waiting[] = [];
  private flying: Waiting[] = [];
  private running: Promise<void> | null = null;
  /** How many changes were made, and how many of them the engine has. */
  private made = 0;
  /** The last answer took long. */
  private slow = false;
  /** When the changes on their way were sent. */
  private sent = 0;
  private known = 0;
  /** What waits for a number of changes, and goes before everything that was written after them. */
  private guests: { from: number; run: () => Promise<void> }[] = [];
  private past: Past[] = [];
  private future: Past[] = [];
  /** Steps taken back that only the engine knew. */
  private behind = 0;
  private typing: Typing | null = null;
  private last = 0;
  private failed = false;

  constructor(o: MarkdownOpened) {
    this.session = o.session;
    this.lines = new Lines(o.text);
    this.moods = new Moods(() => this.lines.text);
    this.adopt(o);
  }
  /** Takes everything from an answer that shows the whole document. */
  adopt(o: MarkdownOpened): void {
    this.lines.set(o.text);
    this.moods.reset();
    this.queue = [];
    this.known = this.made;
    this.past = [];
    this.future = [];
    this.behind = 0;
    this.typing = null;
    [this.name.value, this.folder.value, this.saved.value] = [o.name, o.folder, o.saved];
    const end = this.lines.length,
      s = this.selection.value;
    this.selection.value = { start: Math.min(s.start, end), end: Math.min(s.end, end) };
    this.extras.value = [];
    this.outside.value = null;
    this.reframe(o.frame);
    this.version.value++;
    this.heard.forEach((f) => f(null));
  }
  private reframe(f: MdFrame): void {
    this.parts = f.parts;
    this.pieces.clear();
    this.lasting.clear();
    this.headings.value = f.headings;
    this.diagnostics.value = f.diagnostics;
    this.meta.value = f.meta;
    this.state.value = f.state;
    this.marks();
    this.drawn.value++;
    this.patched.forEach((x) => x(null));
  }
  private marks(): void {
    this.undoable.value = this.past.length > 0 || (this.state.value.undo && !this.waits);
    this.redoable.value = this.future.length > 0 || this.behind > 0;
  }
  private get waits(): boolean {
    return this.queue.length + this.flying.length > 0;
  }
  get locked(): boolean {
    return this.state.value.guessed || this.frozen.value;
  }
  /** The source field can hold the whole document up to this size. Folded lines may be hidden. */
  fitsField(count = this.lines.count): boolean {
    return count <= 3000 && this.lines.length <= 200_000;
  }

  // ---- writing ----
  private make(edits: MdEdit[]): Made {
    const { back, touched } = this.lines.apply(edits);
    for (const t of touched) this.moods.change(t.from, t.gone, t.came);
    this.version.value++;
    this.heard.forEach((f) => f(touched));
    return { edits, back };
  }
  /** Makes a change at once. Letters typed one after the other become one step back. */
  edit(c: MdChange, kind: 'typed' | 'whole' = 'whole'): boolean {
    if (this.locked || !c.edits.length) return false;
    const before = this.selection.value,
      made = this.make(c.edits),
      after = { ...c.selection };
    const joined = kind === 'typed' && this.goesOn(c);
    if (kind === 'whole') this.typing = null;
    this.selection.value = after;
    const own = joined ? this.past.at(-1) : undefined;
    if (own) {
      own.made.push(made);
      own.after = after;
    } else this.past.push({ made: [made], before, after });
    if (this.past.length > 5000) this.past.shift();
    this.future = [];
    this.behind = 0;
    this.saved.value = false;
    this.send({ step: { step: 'change', change: c, before, joined: !!own }, made: [made] });
    return true;
  }
  private goesOn(c: MdChange): boolean {
    const now = performance.now(),
      e = c.edits.length === 1 ? c.edits[0]! : null,
      t = this.typing,
      soon = now - this.last < PAUSE;
    this.last = now;
    this.typing = null;
    if (!e || e.text.length > 40 || e.text.includes('\n') || (e.text && e.range.end > e.range.start && !t)) return false;
    const kind = e.text ? 'in' : 'out',
      room = /^\s/.test(e.text);
    // Input methods replace what they wrote before, which is part of the same word.
    const meets = !!t && (e.range.end === t.end || e.range.start === t.end || (kind === 'out' && e.range.end === t.at));
    const start = meets && kind === 'in' ? Math.min(t.at, e.range.start) : e.range.start;
    this.typing = { at: start, end: e.range.start + e.text.length, kind, room };
    // Every step needs another parse. Only large documents trade word-by-word undo for fewer parses.
    const word = !(t?.room && !room) || (this.queue.length > 0 && (this.slow || now - this.sent > SLOW) && !this.fitsField());
    return !!t && meets && soon && t.kind === kind && word && this.past.length > 0 && !this.future.length;
  }
  /** The next letter starts a step of its own. */
  pause(): void {
    this.typing = null;
  }
  async undo(): Promise<void> {
    if (this.locked) return;
    const p = this.past.pop();
    this.typing = null;
    if (!p) return this.older('undo');
    const made = [...p.made].reverse().map((m) => this.make(m.back));
    this.future.push(p);
    this.selection.value = p.before;
    this.extras.value = [];
    this.send({ step: { step: 'undo' }, made });
  }
  async redo(): Promise<void> {
    if (this.locked) return;
    this.typing = null;
    if (this.behind) return this.older('redo');
    const p = this.future.pop();
    if (!p) return;
    const made = p.made.map((m) => this.make(m.edits));
    this.past.push(p);
    this.selection.value = p.after;
    this.extras.value = [];
    this.send({ step: { step: 'redo' }, made });
  }
  /** Steps from before a crash are only known to the engine. */
  private async older(step: 'undo' | 'redo'): Promise<void> {
    await this.flush();
    if (step === 'undo' ? !this.state.value.undo : !this.behind) return;
    this.frozen.value = true;
    try {
      const r = await this.wish({ ask: 'steps', steps: [{ step }] });
      if (r.answer.type !== 'patch' || !r.answer.data[1]) return;
      const c = r.answer.data[1];
      const m = this.make(c.edits);
      this.follow(r.answer.data[0], [{ step: { step }, made: [m] }]);
      this.selection.value = { ...c.selection };
      this.behind += step === 'undo' ? 1 : -1;
      this.saved.value = r.saved;
    } catch (e) {
      report(e);
    } finally {
      this.frozen.value = false;
      this.marks();
    }
  }

  // ---- the engine ----
  private send(w: Waiting): void {
    this.queue.push(w);
    this.made++;
    this.marks();
    this.running ??= this.start();
  }
  private start(): Promise<void> {
    return this.pump().finally(() => {
      this.running = this.queue.length && !this.failed ? this.start() : null;
      if (!this.running) void this.serve();
    });
  }
  private async pump(): Promise<void> {
    // Keys that follow each other within one frame travel together.
    await new Promise((r) => setTimeout(r));
    while (this.queue.length) {
      this.flying = this.queue.splice(0, 2000);
      this.sent = performance.now();
      try {
        const r = await this.wish({ ask: 'steps', steps: this.flying.map((w) => w.step) });
        this.slow = performance.now() - this.sent > SLOW;
        const own = this.flying;
        this.flying = [];
        this.known += own.length;
        if (r.answer.type === 'patch') this.follow(r.answer.data[0], own);
        else if (r.answer.type === 'frame') {
          // So much was written that earlier states were given up.
          this.past = [];
          this.reframe(r.answer.data);
        }
        this.failed = false;
        if (!this.queue.length) this.saved.value = r.saved;
        this.marks();
        await this.serve();
      } catch (e) {
        this.flying = [];
        this.queue = [];
        await this.repair(e);
        this.known = this.made;
        await this.serve();
        return;
      }
    }
  }
  private async serve(): Promise<void> {
    const due = this.guests.filter((g) => g.from <= this.known);
    this.guests = this.guests.filter((g) => g.from > this.known);
    for (const g of due) await g.run();
  }
  /** Asks once the engine has what was written up to now. Neither the preview nor later letters come before it. */
  private next<T>(f: () => Promise<T>): Promise<T> {
    if (!this.running) return f();
    return new Promise<T>((done, no) => this.guests.push({ from: this.made, run: () => f().then(done, no) }));
  }
  /** The engine did not take a change. The text here is what counts, so all of it is sent once more. */
  private async repair(e: unknown): Promise<void> {
    if (this.failed) return;
    this.failed = true;
    report(e);
    try {
      const r = await this.wish({ ask: 'text' });
      if (r.answer.type !== 'text') return;
      const whole = change([{ range: { start: 0, end: r.answer.data.length }, text: this.lines.all() }], 0);
      await this.wish({ ask: 'steps', steps: [{ step: 'change', change: whole, before: { start: 0, end: 0 }, joined: false }] });
      const f = await this.wish({ ask: 'frame' });
      this.past = [];
      this.future = [];
      if (f.answer.type === 'frame') this.reframe(f.answer.data);
      this.failed = false;
    } catch {
      // Stays as it is; the next change tries again.
      this.failed = false;
    }
  }
  private follow(p: MdPatch, by: Waiting[]): void {
    const { parts } = this,
      old = p.from + p.gone;
    const gone = parts.slice(p.from, old).map((x) => {
      const key = keyOf(x),
        n = this.lasting.get(key);
      this.pieces.delete(key);
      this.lasting.delete(key);
      return n;
    });
    if (p.gone === p.parts.length) gone.forEach((n, i) => n !== undefined && this.lasting.set(keyOf(p.parts[i]!), n));
    const tail = parts.slice(old);
    if (p.by) for (const t of tail) [t[3], t[4]] = [t[3] + p.by, t[4] + p.by];
    this.parts = [...parts.slice(0, p.from), ...p.parts, ...tail];
    for (const x of p.pieces) this.pieces.set(keyOf(x.part), x);
    if (p.redraw.length) {
      const ids = new Set(p.redraw);
      for (const x of this.parts) if (ids.has(x[0])) this.pieces.delete(keyOf(x));
    }
    const all = by.flatMap((w) => w.made);
    const on = (n: number, after: boolean) => all.reduce((at, m) => moved(at, m.edits, after), n);
    this.headings.value = p.headings ?? this.headings.value.map((h) => ({ ...h, start: on(h.start, false) }));
    this.diagnostics.value =
      p.diagnostics ??
      this.diagnostics.value.map((d) => ({ ...d, range: { start: on(d.range.start, false), end: on(d.range.end, true) } }));
    this.meta.value = p.meta;
    this.state.value = p.state;
    this.drawn.value++;
    this.patched.forEach((f) => f(p));
  }
  /** A number for a part that stays while someone writes in it. */
  lastingOf(key: string): number {
    let n = this.lasting.get(key);
    if (n === undefined) this.lasting.set(key, (n = ++this.count));
    return n;
  }
  wish(wish: MdWish): Promise<MarkdownReply> {
    return ask<MarkdownReply>({ act: 'wish', session: this.session, wish });
  }
  /** Resolves once the engine knows everything that was written. */
  async flush(): Promise<void> {
    while (this.running) await this.running;
  }
  /** Where a place of the tree is in the text as it is now. */
  ahead(at: number, after = true): number {
    let n = at;
    for (const w of [...this.flying, ...this.queue]) for (const m of w.made) n = moved(n, m.edits, after);
    return n;
  }
  /** Where a place of the text was when the tree was made. */
  behindOf(at: number): number {
    let n = at;
    for (const w of [...this.flying, ...this.queue].reverse()) for (const m of [...w.made].reverse()) n = moved(n, m.back, false);
    return n;
  }
  /** The part a place of the tree is in, or the one before it. */
  partAt(at: number): number {
    let a = 0,
      z = this.parts.length - 1;
    while (a < z) {
      const m = (a + z + 1) >> 1;
      if (this.parts[m]![3] <= at) a = m;
      else z = m - 1;
    }
    return a;
  }
  async look(from: number, count: number): Promise<void> {
    const v = this.state.value.version,
      r = await this.wish({ ask: 'look', from, count });
    // Parts have other places after a change; they are asked for again then.
    if (r.answer.type !== 'pieces' || v !== this.state.value.version) return;
    for (const x of r.answer.data) this.pieces.set(keyOf(x.part), x);
    this.drawn.value++;
  }
  /** Lets the engine work out a change for the selection, and makes it. */
  async command(command: MdCommand, at = this.selection.value): Promise<boolean> {
    for (let i = 0; i < 3; i++) {
      await this.flush();
      const v = this.version.value,
        r = await this.wish({ ask: 'command', at, command });
      if (r.answer.type === 'change' && v === this.version.value) return this.edit(r.answer.data);
    }
    return false;
  }
  async assets(): Promise<MdAsset[]> {
    await this.flush();
    const r = await this.wish({ ask: 'assets' });
    return r.answer.type === 'assets' ? r.answer.data : [];
  }

  // ---- the file ----
  async agree(utf8: boolean): Promise<void> {
    const r = await ask<MarkdownReply>({ act: 'agree', session: this.session, utf8 });
    if (r.answer.type === 'frame') this.reframe(r.answer.data);
  }
  private async store(f: () => Promise<MarkdownSaved>, copy = false): Promise<MarkdownSaved> {
    this.saving.value = true;
    try {
      const v = this.version.value,
        r = await this.next(f);
      if (r.state === 'saved' && !copy) {
        [this.name.value, this.folder.value] = [r.name, r.folder];
        if (v === this.version.value) this.saved.value = true;
        this.outside.value = null;
        this.pause();
      }
      return r;
    } finally {
      this.saving.value = false;
    }
  }
  save(over = false): Promise<MarkdownSaved> {
    return this.store(() => ask({ act: 'save', session: this.session, over }));
  }
  saveAs(grant: string, copy = false): Promise<MarkdownSaved> {
    return this.store(() => ask({ act: 'saveAs', session: this.session, grant, copy }), copy);
  }
  async moved(grant: string): Promise<[string, string][]> {
    await this.flush();
    return ask({ act: 'moved', session: this.session, grant });
  }
  async compare(): Promise<MdCompared> {
    await this.flush();
    return ask({ act: 'outside', session: this.session });
  }
  /** Goes on from the file as it is now, with the text as it is here. */
  async seen(): Promise<void> {
    await ask({ act: 'seen', session: this.session });
    this.saved.value = false;
    this.outside.value = null;
  }
  async reload(): Promise<void> {
    await this.flush();
    this.adopt(await ask<MarkdownOpened>({ act: 'reload', session: this.session }));
  }
  async follows(): Promise<void> {
    this.name.value = await ask<string>({ act: 'follow', session: this.session });
    this.outside.value = null;
  }
  files(addresses: string[]): Promise<MarkdownFile[]> {
    return ask({ act: 'files', session: this.session, addresses });
  }
  /** Another Markdown file this one links to, when it may be opened. */
  beside(address: string): Promise<OpenedFile | null> {
    return ask({ act: 'beside', session: this.session, address });
  }
  async allowFolder(): Promise<boolean> {
    const ok = await ask<boolean>({ act: 'allowFolder', session: this.session });
    if (ok) this.allowed.value++;
    return ok;
  }
  /** The address of a file a person picked, or nothing. */
  async choose(picture: boolean): Promise<string | null> {
    const a = await ask<string | null>({ act: 'choose', session: this.session, picture });
    if (a) this.allowed.value++;
    return a;
  }
  async keep(f: OpenedFile, name: string): Promise<string> {
    const a = await ask<string>({ act: 'keep', session: this.session, handle: f.handle, name });
    this.allowed.value++;
    return a;
  }
  /** Makes pages or another document of the present text. The result can only be saved while nothing changes. */
  async stage(steps: Operation[], extras: JobInput[] = []): Promise<string> {
    await this.flush();
    const s = await ask<MarkdownStage>({ act: 'stage', session: this.session, steps, extras, resource: settings.resource });
    return s.job;
  }
  isStaged(job: string): Promise<boolean> {
    return ask({ act: 'isStaged', session: this.session, job });
  }
  /** Nothing when the text, a file, a font or a setting is another one by now. */
  async saveStage(job: string, grant: string): Promise<Saved[] | null> {
    await this.flush();
    const s = await ask<MarkdownStaged>({ act: 'saveStage', session: this.session, job, grant, conflict: 'number' });
    return s.stale ? null : s.files;
  }
  close(): void {
    this.heard.clear();
    this.patched.clear();
    void ask({ act: 'close', session: this.session }).catch(() => undefined);
  }
}
