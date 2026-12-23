/** Pictures and formulas of an open document. Nothing is shown from a place that nobody allowed. */
import type { MarkdownFile } from '@/bindings/MarkdownFile';
import type { MdAsset } from '@/bindings/MdAsset';
import { drawMarkdown, type Pixels } from '@/lib/bridge';
import { paint } from '@/lib/tiles';
import type { Desk } from './desk';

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
    private act: { allow: () => void; relink: (address: string) => void },
    /** Told when a box got another size. */
    private sized: () => void,
  ) {}
  forget(): void {
    this.files.clear();
    this.drawn.clear();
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
