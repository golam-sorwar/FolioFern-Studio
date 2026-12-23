/** Pictures and formulas of an open document. Nothing is shown from a place that nobody allowed. */
import { h, render } from 'vue';
import type { MarkdownDrawing } from '@/bindings/MarkdownDrawing';
import type { MarkdownFile } from '@/bindings/MarkdownFile';
import type { MdDrawingKind } from '@/bindings/MdDrawingKind';
import type { MdDrawingNote } from '@/bindings/MdDrawingNote';
import type { MdAsset } from '@/bindings/MdAsset';
import { drawMarkdown, type Pixels } from '@/lib/bridge';
import { paint } from '@/lib/tiles';
import { copyText } from '@/lib/clipboard';
import { call } from '@/lib/bridge';
import { notify, report } from '@/lib/store';
import FenceDrawing from '@/markdown/FenceDrawing.vue';
import { fence, placeOf } from './drawings';
import { ask, keyOf, type Desk } from './desk';
import type { Fenced } from './preview';

const KEPT = 60;
/** Keeps the last few drawings, so that a part drawn again does not flicker. */
class Kept<T> {
  private list = new Map<string, T>();
  get(key: string): T | undefined {
    const v = this.list.get(key);
    if (v !== undefined) {
      this.list.delete(key);
      this.list.set(key, v);
    }
    return v;
  }
  set(key: string, v: T): void {
    this.list.set(key, v);
    if (this.list.size > KEPT) this.list.delete(this.list.keys().next().value!);
  }
  clear(): void {
    this.list.clear();
  }
}
export class Figures {
  private files = new Map<string, MarkdownFile>();
  private asked = new Map<string, ((s: MarkdownFile) => void)[]>();
  private drawn = new Kept<Promise<Pixels>>();
  private busy = 0;
  private queue: (() => void)[] = [];
  constructor(
    private desk: Desk,
    private act: {
      allow: () => void;
      relink: (address: string) => void;
      /** A place in the tree where something is wrong. */
      show: (at: number) => void;
      /** Another file for a drawing whose source stands there. */
      data: (block: Fenced, name: string) => void;
    },
    /** Told when a box got another size. */
    private sized: () => void,
  ) {}
  forget(): void {
    this.files.clear();
    this.drawn.clear();
    this.latest.clear();
  }
  // ---- diagrams, charts and maps ----
  private names = new Map<string, number>();
  private count = 0;
  private latest = new Kept<{ of: string; made: MarkdownDrawing }>();
  private wanted = new Map<number, { box: HTMLElement; f: Fenced }>();
  private inHand = new Set<number>();
  /** Boxes that hold a component, which has to be taken down with them. */
  private held = new Set<HTMLElement>();
  /** Takes down what left the page. */
  tidy(all = false): void {
    for (const x of this.held)
      if (all || !x.isConnected) {
        render(null, x);
        this.held.delete(x);
      }
  }
  private nameOf(f: Fenced): number {
    const key = `${this.desk.lastingOf(keyOf(f.part))}/${f.nth}`;
    let n = this.names.get(key);
    if (n === undefined) this.names.set(key, (n = ++this.count));
    return n;
  }
  /** Fences whose part is still in the document. */
  private present(): number[] {
    const parts = new Set(this.desk.lasting.values());
    for (const k of this.names.keys()) if (!parts.has(parseInt(k))) this.names.delete(k);
    return [...this.names.values()];
  }
  drawing = (box: HTMLElement, f: Fenced): void => {
    const n = this.nameOf(f),
      old = this.latest.get(String(n));
    // Until the new one is there, the one before keeps the place.
    if (old) this.put(box, f, n, old.made);
    if (old?.of === `${f.language} ${f.info}\n${f.source}`) return;
    this.wanted.set(n, { box, f });
    if (!this.inHand.has(n)) void this.work(n);
  };
  /** Draws a fence until nothing newer waits. What was typed over in the meantime is never drawn. */
  private async work(n: number): Promise<void> {
    this.inHand.add(n);
    for (let w = this.wanted.get(n); w; w = this.wanted.get(n)) {
      const { box, f } = w;
      let made: MarkdownDrawing;
      try {
        made = await this.take(() => {
          this.wanted.delete(n);
          return ask<MarkdownDrawing>({
            act: 'drawing',
            session: this.desk.session,
            fence: fence(n, f.language, f.info, f.source),
            keep: this.present(),
          });
        });
      } catch {
        const trouble = { line: 0, column: 0, message: 'This could not be drawn.' };
        made = { drawing: { svg: '', w: 0, h: 0, alt: '', notes: [], table: [], spots: [], stale: false, trouble }, lacks: [] };
      }
      this.latest.set(String(n), { of: `${f.language} ${f.info}\n${f.source}`, made });
      const now = this.wanted.get(n)?.box ?? box;
      if (now.isConnected) this.put(now, f, n, made);
    }
    this.inHand.delete(n);
  }
  private put(box: HTMLElement, f: Fenced, n: number, made: MarkdownDrawing): void {
    const source = box.lastElementChild as HTMLElement;
    let host = box.firstElementChild as HTMLElement;
    if (host === source) {
      host = document.createElement('div');
      box.prepend(host);
      this.held.add(host);
    }
    source.hidden = !!made.drawing?.svg;
    const wish = (k: string) => f.block.attributes.pairs.find((x) => x[0] === k)?.[1] ?? '',
      percent = /^(\d{1,3}(?:\.\d+)?)%$/.exec(wish('width'));
    render(
      made.drawing
        ? h(FenceDrawing, {
            made,
            caption: wish('caption'),
            share: percent ? Math.min(1, Math.max(0.05, Number(percent[1]) / 100)) : 1,
            where: this.lines(f),
            onShow: (x: MdDrawingNote) => this.act.show(placeOf(f.block, x) - f.part[3] + this.startOf(f)),
            onCopy: () => void this.copy(f),
            onSave: (kind: MdDrawingKind) => void this.save(f, n, kind),
            onAllow: this.act.allow,
            onChoose: (name: string) => this.act.data(f, name),
          })
        : null,
      host,
    );
    this.sized();
  }
  /** Gives lines of the document as it is now. Reading the version draws them again when lines are added above. */
  private lines(f: Fenced): (n: MdDrawingNote) => [number, number] {
    const { desk } = this;
    let of = '',
      start = 0;
    return (n) => {
      const now = `${desk.version.value} ${desk.drawn.value}`;
      if (now !== of) [of, start] = [now, this.startOf(f)];
      return desk.lines.place(desk.ahead(placeOf(f.block, n) - f.part[3] + start));
    };
  }
  /** Where the part of a fence begins now. */
  startOf(f: Fenced): number {
    const key = keyOf(f.part);
    return this.desk.parts.find((p) => keyOf(p) === key)?.[3] ?? f.part[3];
  }
  private async copy(f: Fenced): Promise<void> {
    if (await copyText(f.source)) notify('Source copied');
  }
  private async save(f: Fenced, n: number, kind: MdDrawingKind): Promise<void> {
    try {
      const g = await call('pickSave', { name: `${f.language}.${kind}` });
      if (!g) return;
      const own = fence(n, f.language, f.info, f.source);
      notify('Saved', await ask<string>({ act: 'saveDrawing', session: this.desk.session, fence: own, kind, grant: g.grant }));
    } catch (e) {
      report(e);
    }
  }
  private async take<T>(f: () => Promise<T>): Promise<T> {
    if (this.busy >= 2) await new Promise<void>((r) => this.queue.push(r));
    this.busy++;
    try {
      return await f();
    } finally {
      this.busy--;
      this.queue.shift()?.();
    }
  }
  private state(address: string): Promise<MarkdownFile> {
    const known = this.files.get(address);
    if (known) return Promise.resolve(known);
    if (!this.asked.size)
      setTimeout(() => {
        const list = [...this.asked];
        this.asked.clear();
        void this.desk
          .files(list.map((x) => x[0]))
          .catch(() => list.map((): MarkdownFile => 'missing'))
          .then((s) =>
            list.forEach(([a, done], i) => {
              const own = s[i] ?? 'missing';
              this.files.set(a, own);
              done.forEach((f) => f(own));
            }),
          );
      });
    return new Promise((done) => this.asked.set(address, [...(this.asked.get(address) ?? []), done]));
  }
  private say(box: HTMLElement, words: string, alt: string, button?: { label: string; run: () => void }): void {
    box.classList.add('none');
    const t = document.createElement('span');
    t.textContent = alt ? `${alt}: ${words}` : words;
    box.replaceChildren(t);
    if (button) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'link';
      b.textContent = button.label;
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        button.run();
      });
      box.append(b);
    }
    this.sized();
  }
  picture = (box: HTMLElement, a: MdAsset, alt: string): void => {
    void this.fill(box, a, alt).catch(() => this.say(box, 'This picture can’t be shown.', alt));
  };
  private async fill(box: HTMLElement, a: MdAsset, alt: string): Promise<void> {
    const name = decode(a.address.split(/[?#]/)[0]!.split('/').pop() ?? '');
    if (a.place === 'remote') return this.say(box, 'A picture on the internet, which is never loaded.', alt);
    if (a.place === 'absolute')
      return this.say(box, 'A picture at a fixed place on one computer.', alt, {
        label: 'Relink…',
        run: () => this.act.relink(a.address),
      });
    if (a.place === 'local') {
      const s = await this.state(a.address);
      if (s === 'missing')
        return this.say(box, `${name} wasn’t found.`, alt, { label: 'Relink…', run: () => this.act.relink(a.address) });
      if (s === 'ask')
        return this.say(box, `${name} is shown after you allow its folder.`, alt, { label: 'Allow…', run: this.act.allow });
      if (s !== 'ready') return this.say(box, 'A picture on the internet, which is never loaded.', alt);
    }
    const ratio = Math.min(2, devicePixelRatio || 1),
      key = `p${a.address}`;
    let p = this.drawn.get(key);
    if (!p) {
      p = this.take(() =>
        drawMarkdown({ act: 'picture', session: this.desk.session, address: a.address, max: Math.round(1200 * ratio) }),
      );
      this.drawn.set(key, p);
    }
    const x = await p,
      c = paint(x);
    c.setAttribute('role', 'img');
    c.setAttribute('aria-label', alt || name || 'Picture');
    c.style.width = `${x.full[0]}px`;
    c.style.aspectRatio = `${x.full[0]} / ${x.full[1]}`;
    const own = box.dataset.width;
    if (own) c.style.width = /%$/.test(own) ? own : `${own}px`;
    else if (box.style.width) c.style.width = '100%';
    box.replaceChildren(c);
    this.sized();
  }
  formula = (box: HTMLElement, tex: string, display: boolean): void => {
    const words = document.createElement('code');
    words.textContent = tex;
    box.replaceChildren(words);
    // The size and colour are those of the text around it, which are known once it is in the page.
    requestAnimationFrame(() => {
      if (!box.isConnected) return;
      const style = getComputedStyle(box),
        ratio = Math.min(2, devicePixelRatio || 1),
        size = parseFloat(style.fontSize) * (display ? 1.15 : 1),
        colour = (style.color.match(/[\d.]+/g) ?? []).slice(0, 3).map((n) => Math.round(Number(n))) as [number, number, number];
      const key = `f${display} ${size * ratio} ${colour.join()} ${tex}`;
      let p = this.drawn.get(key);
      if (!p) {
        p = this.take(() => drawMarkdown({ act: 'formula', formula: { tex, display, size: size * ratio, colour } }));
        this.drawn.set(key, p);
      }
      p.then(
        (x) => {
          const c = paint(x);
          c.setAttribute('role', 'img');
          c.setAttribute('aria-label', `Formula ${tex}`);
          c.style.width = `${x.width / ratio}px`;
          c.style.height = `${x.height / ratio}px`;
          if (!display) c.style.verticalAlign = `${-x.full[1] / ratio}px`;
          box.replaceChildren(c);
          this.sized();
        },
        () => {
          box.classList.add('wrong');
          box.title = 'This formula has a mistake or uses a sign that isn’t known.';
        },
      );
    });
  };
}
export function decode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}
