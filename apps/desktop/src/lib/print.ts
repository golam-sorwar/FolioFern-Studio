/** Prints page pictures through the system dialog, without the application's name in headers. */
import { draw, windowDo } from './bridge';
import { paint } from './tiles';
import { stem } from './format';

export async function printPages(
  session: string,
  pages: { width: number; height: number }[],
  list: number[],
  title: string,
  progress: (n: number) => boolean,
): Promise<void> {
  const host = document.createElement('div'),
    sheet = new CSSStyleSheet(),
    urls: string[] = [],
    first = pages[list[0] ?? 0];
  if (!first) return;
  host.id = 'sheets';
  sheet.replaceSync(`@page { size: ${first.width}pt ${first.height}pt; margin: 0 }`);
  const name = document.title;
  try {
    for (const [n, i] of list.entries()) {
      if (!progress(n)) return;
      const p = pages[i];
      if (!p) continue;
      const scale = Math.min(200 / 72, 4096 / Math.max(p.width, p.height)),
        c = paint(
          await draw('tile', {
            session,
            page: i,
            scale,
            x: 0,
            y: 0,
            w: Math.floor(p.width * scale),
            h: Math.floor(p.height * scale),
          }),
        );
      const blob = await new Promise<Blob | null>((r) => c.toBlob(r, 'image/png'));
      c.width = 0;
      if (!blob) throw new Error('print');
      const img = new Image();
      img.src = URL.createObjectURL(blob);
      urls.push(img.src);
      host.append(img);
      await img.decode();
    }
    document.adoptedStyleSheets.push(sheet);
    document.body.append(host);
    document.title = stem(title);
    await windowDo('print');
  } finally {
    // Some systems return before the pages have been handed over.
    setTimeout(() => {
      host.remove();
      document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
      urls.forEach((u) => URL.revokeObjectURL(u));
    }, 60_000);
    setTimeout(() => {
      document.title = name;
    }, 1500);
  }
}
/** Parses 1-3, 5 for printing; null when invalid. */
export function pageList(text: string, count: number): number[] | null {
  const t = text.trim().toLowerCase(),
    out = new Set<number>();
  if (!t || t === 'all') return Array.from({ length: count }, (_, i) => i);
  for (const part of t.split(',')) {
    const m = /^\s*(\d+)\s*(?:-\s*(\d+)\s*)?$/.exec(part);
    if (!m) return null;
    const a = Number(m[1]),
      b = Number(m[2] ?? m[1]);
    if (a < 1 || b > count || b < a) return null;
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  return [...out];
}
