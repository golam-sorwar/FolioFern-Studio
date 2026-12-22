/**
 * Plain requests such as “Extract pages 5–12” turned into steps by fixed rules. Only what is typed in
 * the search box is read, never the words of a document, and nothing runs before the steps were shown.
 */
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Kind } from '@/bindings/Kind';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import { describe } from './describe';
import { start, toolById, type Plan, type Tool, type Values } from './tools';

type FormTool = Extract<Tool, { view: 'form' }>;
export interface Command {
  title: string;
  /** What kind of file it works on. */
  kind: Kind;
  combine: boolean;
  steps: string[];
  output: string;
  build: (files: OpenedFile[]) => Plan;
}
export interface Reading {
  commands: Command[];
  /** A part that looks like an instruction but isn’t understood. */
  missed: string;
}

interface Part {
  from: Kind;
  to: Kind;
  steps: (f: OpenedFile[]) => Operation[];
  /** End of the file name. */
  end: string;
  combine?: boolean;
}

const lead = String.raw`(?:(?:these|this|those|the|all|my|every|each|selected|open|current|of)\s+)*`,
  imageWord = String.raw`(?:photos?|pictures?|images?|jpe?gs?|pngs?|heics?|webps?|avifs?|tiffs?)`,
  pdfWord = String.raw`(?:pdfs?|pdf files?|documents?|scans?|scanned pages?|scanned documents?|pages)`;
/** The kinds of file a few words can mean; none when they are something else. */
function kinds(words: string): Kind[] {
  const w = words.trim();
  if (new RegExp(`^${lead}(?:files?|it|them)?$`).test(`${w} `.trimStart()) || new RegExp(`^${lead}$`).test(`${w} `))
    return ['pdf', 'image'];
  if (new RegExp(`^${lead}${imageWord}$`).test(w)) return ['image'];
  if (new RegExp(`^${lead}${pdfWord}$`).test(w)) return ['pdf'];
  return [];
}

const unit: Record<string, number> = { kb: 1e3, mb: 1e6, gb: 1e9, kib: 1024, mib: 1024 ** 2, gib: 1024 ** 3 };
const sizeWords = String.raw`(?:to\s+)?(below|under|less than|smaller than|within|at most|up to|max|maximum|no more than|to)?\s*(\d[\d.,]*)\s*([kmg]i?b)\b`;
/** “below” leaves out the size itself; “at most” includes it. */
function limitOf(m: RegExpExecArray): number | undefined {
  const text = /^\d{1,3}(,\d{3})+$/.test(m[2]!) ? m[2]!.replaceAll(',', '') : m[2]!.replace(',', '.');
  const n = Number(text) * unit[m[3]!]!;
  const strict = /below|under|less|smaller/.test(m[1] ?? '');
  const limit = strict ? Math.ceil(n - 1) : Math.floor(n);
  return limit >= 1 ? limit : undefined;
}
function takeSize(t: string): { rest: string; limit?: number } | null {
  const m = new RegExp(sizeWords).exec(t);
  if (!m) return { rest: t };
  const limit = limitOf(m);
  return limit ? { rest: `${t.slice(0, m.index)} ${t.slice(m.index + m[0].length)}`.replace(/\s+/g, ' ').trim(), limit } : null;
}

/** “5 to 12, 15 and the last” as the page list every tool takes. */
export function pageList(t: string): string | null {
  const first = /^(?:the )?first (\d+)(?: pages?)?$/.exec(t);
  if (first) return Number(first[1]) > 1 ? `1-${first[1]}` : '1';
  const one = /^(?:the )?(first|last|odd|even)(?: pages?)?$/.exec(t);
  if (one) return one[1] === 'first' ? '1' : one[1]!;
  const m = /^(?:the )?pages? (.+)$/.exec(t);
  if (!m) return null;
  const list = m[1]!
    .replace(/\s*(?:-|\bto\b|\bthrough\b|\buntil\b)\s*/g, '-')
    .replace(/\s*(?:,\s*and\b|,|\band\b)\s*/g, ',')
    .replace(/the /g, '')
    .replaceAll(',', ', ');
  return /^(?:[1-9]\d*|last|odd|even|all)(?:-(?:[1-9]\d*|last))?(?:, (?:[1-9]\d*|last|odd|even)(?:-(?:[1-9]\d*|last))?)*$/.test(
    list,
  )
    ? list
    : null;
}

const pictureFormats: Record<string, ImageFormat> = {
  jpg: 'jpeg',
  jpeg: 'jpeg',
  png: 'png',
  webp: 'webp',
  avif: 'avif',
  tiff: 'tiff',
  tif: 'tiff',
  bmp: 'bmp',
  gif: 'gif',
};
const documentTools: Record<string, string> = {
  word: 'pdf-to-word',
  docx: 'pdf-to-word',
  excel: 'pdf-to-excel',
  xlsx: 'pdf-to-excel',
  csv: 'pdf-to-csv',
  powerpoint: 'pdf-to-powerpoint',
  pptx: 'pdf-to-powerpoint',
  text: 'pdf-to-text',
  txt: 'pdf-to-text',
  markdown: 'pdf-to-markdown',
  html: 'pdf-to-html',
  'pdf/a': 'archive-pdf',
};
const lossy = ['jpeg', 'webp', 'avif'];
/** Whatever the picture is, or JPG where that format has no quality to lower. */
const ownFormat = (f: OpenedFile[]): ImageFormat => {
  const own = f[0]?.info?.type === 'image' ? pictureFormats[f[0].info.format.toLowerCase()] : undefined;
  return own && lossy.includes(own) ? own : 'jpeg';
};
const encode = (format: ImageFormat, maxBytes?: number): Operation => ({
  op: 'encode',
  format,
  ...(maxBytes ? { maxBytes, minQuality: 40, allowResize: false } : {}),
});
const upright: Operation = { op: 'orient', mode: 'auto' };
const pdf = (end: string, ...steps: Operation[]): Part => ({ from: 'pdf', to: 'pdf', steps: () => steps, end });
const picture = (end: string, steps: (f: OpenedFile[]) => Operation[]): Part => ({ from: 'image', to: 'image', steps, end });
const borrowed = (id: string, from: Kind, to: Kind, end: string, values: Values = {}, combine = false): Part[] => {
  const t = toolById(id) as FormTool | undefined;
  return t ? [{ from, to, end, combine, steps: (f) => t.build({ ...start(t.fields), ...values }, f).steps }] : [];
};

const names = (code: string): string[] => {
  const special: Record<string, string> = {
    chi_sim: 'simplified chinese',
    chi_tra: 'traditional chinese',
    ell: 'greek',
    nor: 'norwegian',
    msa: 'malay',
  };
  const plain = (() => {
    try {
      return new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' }).of(code.split('_')[0]!)?.toLowerCase();
    } catch {
      return undefined;
    }
  })();
  return [code.toLowerCase(), special[code], code === 'ben' ? 'bengali' : undefined, special[code] ? undefined : plain].filter(
    (x): x is string => !!x,
  );
};
function languagesIn(t: string, installed: string[]): string[] | null {
  const out: string[] = [];
  for (const w of t.split(/\s*(?:,\s*and\b|,|\band\b|\+|&)\s*/).filter(Boolean)) {
    const l = installed.find((x) => names(x).includes(w));
    if (!l) return null;
    if (!out.includes(l)) out.push(l);
  }
  return out.length ? out : null;
}

/** All the ways one instruction can be meant. */
function read(t: string, installed: string[], usual: string[]): Part[] {
  let m: RegExpExecArray | null;
  if ((m = /^(?:extract|keep|save|take)(?: only)? (.+)$/.exec(t))) {
    const pages = pageList(m[1]!);
    if (pages) return [pdf('pages', { op: 'keep-pages', pages })];
  }
  if ((m = /^(?:remove|delete|drop) (.+)$/.exec(t))) {
    const pages = pageList(m[1]!);
    if (pages) return [pdf('edited', { op: 'delete-pages', pages })];
    if (
      new RegExp(
        `^${lead}(?:gps|location|place|exif|photo details|camera details)(?: (?:data|details|from ${lead}${imageWord}))*$`,
      ).test(m[1]!)
    )
      return [picture('clean', () => [{ op: 'metadata', policy: 'remove-personal' }])];
    if (
      (m = new RegExp(`^${lead}(?:metadata|personal (?:data|details|information)|hidden (?:data|details))(?: from (.+))?$`).exec(
        m[1]!,
      ))
    )
      return kinds(m[1] ?? '').map((k) =>
        k === 'pdf' ? pdf('clean', { op: 'sanitise' }) : picture('clean', () => [{ op: 'metadata', policy: 'remove-personal' }]),
      );
  }
  if ((m = /^(?:rotate|turn) (?:(.+?) )?(?:to the )?(left|right|upside down|(?:by )?(90|180|270)(?: ?°| degrees)?)$/.exec(t))) {
    const degrees = m[3] ? Number(m[3]) : ({ left: 270, right: 90 }[m[2]!] ?? 180);
    const pages = m[1] ? pageList(m[1]) : 'all';
    if (pages && pages !== 'all') return [pdf('turned', { op: 'rotate-pages', pages, degrees })];
    return kinds(m[1] ?? '').map((k) =>
      k === 'pdf'
        ? pdf('turned', { op: 'rotate-pages', pages: 'all', degrees })
        : picture('turned', () => [upright, { op: 'rotate', degrees }]),
    );
  }
  if ((m = /^(?:compress|shrink|reduce|make)\b(.*)$/.exec(t)) && !/searchable/.test(t)) {
    const s = takeSize(m[1]!.replace(/\bsmaller$/, '').trim());
    if (s && (s.limit || !t.startsWith('make')))
      return kinds(s.rest).map((k) =>
        k === 'pdf'
          ? pdf('compressed', { op: 'compress-pdf', preset: 'screen', maxBytes: s.limit })
          : picture('compressed', (f) => [
              upright,
              { op: 'metadata', policy: 'remove-personal' },
              s.limit ? encode(ownFormat(f), s.limit) : { op: 'encode', format: ownFormat(f), quality: 80 },
            ]),
      );
  }
  if (
    (m =
      /^(?:(?:convert|change|turn|export|save) )?(.*?) ?\b(?:in)?(?:to|as) (?:an? )?([a-z/]+)(?: (?:files?|pictures?|images?|documents?))?( .+)?$/.exec(
        t,
      ))
  ) {
    const what = kinds(m[1]!),
      format = pictureFormats[m[2]!.replace(/s$/, '')],
      size = m[3] ? takeSize(m[3].trim()) : { rest: '', limit: undefined };
    if (size && !size.rest && what.length) {
      if (format)
        return what.flatMap((k): Part[] =>
          k === 'image'
            ? [
                picture('', () => [
                  upright,
                  { op: 'metadata', policy: 'remove-personal' },
                  size.limit ? encode(format, size.limit) : encode(format),
                ]),
              ]
            : size.limit
              ? []
              : [
                  {
                    from: 'pdf',
                    to: 'image',
                    end: '{part}',
                    steps: () => [
                      { op: 'render-pages', pages: 'all', dpi: 150, format, quality: lossy.includes(format) ? 88 : undefined },
                    ],
                  },
                ],
        );
      if (/^pdfs?$/.test(m[2]!) && what.includes('image')) {
        const [p] = borrowed('images-to-pdf', 'image', 'pdf', '', {}, true);
        if (p)
          return [
            size.limit
              ? { ...p, steps: (f) => [...p.steps(f), { op: 'compress-pdf', preset: 'print', maxBytes: size.limit }] }
              : p,
          ];
      }
      const other = documentTools[m[2]!];
      if (other && what.includes('pdf') && !size.limit)
        return borrowed(other, 'pdf', other === 'archive-pdf' ? 'pdf' : 'document', '');
    }
  }
  if (/searchable|^(?:recogni[sz]e|ocr)\b/.test(t)) {
    m =
      /^make (.*?) ?searchable(?: (?:in|for) (.+))?$/.exec(t) ??
      /^(?:recogni[sz]e|ocr)(?: (?:the )?(?:text|words))?(?: (?:in|on|of) ((?:(?:these|the|all|my) )*(?:scans?|pdfs?|documents?|scanned pages?|pages)))?(?: in (.+))?$/.exec(
        t,
      );
    if (m && (!m[1] || kinds(m[1]).includes('pdf'))) {
      const languages = m[2] ? languagesIn(m[2], installed) : usual;
      if (languages?.length) return [pdf('searchable', { op: 'ocr', languages, mode: 'missing' })];
    }
  }
  if (
    (m = new RegExp(`^(?:resize|scale|make) ?(.*?) ?(?:to )?(?:exactly )?(\\d+) ?(?:x|×|by) ?(\\d+)(?: ?(?:px|pixels?))?$`).exec(
      t,
    )) &&
    kinds(m[1]!).includes('image')
  ) {
    const [width, height] = [Number(m[2]), Number(m[3])];
    if (width && height) return [picture(`${width}x${height}`, () => [upright, { op: 'resize', width, height, mode: 'cover' }])];
  }
  if (
    (m = /^(?:resize|scale) ?(.*?) ?(?:to|by) (\d+) ?(?:%|percent)$/.exec(t)) &&
    kinds(m[1]!).includes('image') &&
    Number(m[2])
  ) {
    const percent = Number(m[2]);
    return [picture('resized', () => [upright, { op: 'resize', percent }])];
  }
  if (
    (m =
      /^(?:resize|scale|limit|cap) ?(.*?) ?(?:(?:to )?(?:the )?long(?:est)? (?:side|edge) ?(?:to|at|of|at most)?|to at most) ?(\d+)(?: ?(?:px|pixels?))?$/.exec(
        t,
      )) &&
    kinds(m[1]!).includes('image') &&
    Number(m[2])
  ) {
    const longest = Number(m[2]);
    return [picture('resized', () => [upright, { op: 'resize', longest, neverUpscale: true }])];
  }
  if (
    (m = /^(?:merge|join|combine|put together)(.*?)(?: ?(?:in)?to (?:one|a|a single) (?:pdf|file|document))?$/.exec(t)) &&
    kinds(m[1]!).length
  ) {
    // Pictures and PDFs can be joined in any mixture.
    return borrowed('merge', 'pdf', 'pdf', 'merged', {}, true);
  }
  if (
    (m = /^(?:make|convert|turn) ?(.*?) ?(?:(?:in)?to )?(?:grey|gray|greyscale|grayscale)$/.exec(t)) &&
    kinds(m[1]!).includes('pdf')
  )
    return [pdf('greyscale', { op: 'grayscale-pdf' })];
  return [];
}

const verbs =
  'extract|keep|save|take|remove|delete|drop|rotate|turn|compress|shrink|reduce|make|convert|change|export|recogni[sz]e|ocr|resize|scale|limit|cap|merge|join|combine';
export const noun: Record<Kind, string> = {
  pdf: 'PDFs',
  image: 'Pictures',
  media: 'Video and sound',
  document: 'Documents',
  file: 'Files',
};

/** Everything a request can mean, each with its steps. `usual` are the recognition languages in the settings. */
export function understand(text: string, installed: string[], usual: string[] = installed): Reading {
  const t = text
    .toLowerCase()
    .replace(/[–—−]/g, '-')
    .replace(/[“”"’.!?]+$/g, '')
    .replace(/\bplease\b/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (!new RegExp(`^(?:${verbs}|put together)\\b`).test(t) && !new RegExp(`^${imageWord} (?:in)?to `).test(t))
    return { commands: [], missed: '' };
  const clauses = t
    .split(new RegExp(`\\s*(?:;|,?\\s+(?:and\\s+)?then\\s+|(?:,\\s*(?:and\\s+)?|\\s+and\\s+)(?=(?:${verbs})\\b))\\s*`))
    .filter(Boolean);
  let chains: Part[][] = [[]];
  for (const c of clauses) {
    const next = read(c, installed, usual);
    // A single word is still a search for a tool.
    if (!next.length) return { commands: [], missed: c.includes(' ') ? c : '' };
    chains = chains.flatMap((x) =>
      next.filter((p) => !x.length || (x.at(-1)!.to === p.from && !p.combine)).map((p) => [...x, p]),
    );
  }
  const title = text.trim().replace(/^./, (c) => c.toUpperCase());
  return {
    missed: chains.length ? '' : t,
    commands: chains.map((parts) => {
      const first = parts[0]!,
        end = [...new Set(parts.map((p) => p.end).filter(Boolean))].join('-');
      const build = (files: OpenedFile[]): Plan => ({
        // The format of a picture is written once, at the end.
        steps: parts.flatMap((p, i) => (i ? p.steps(files).filter((o) => o.op !== 'orient') : p.steps(files))),
        pattern: end ? `{stem}-${end}.{ext}` : '{stem}.{ext}',
        combine: first.combine,
      });
      return {
        title,
        kind: first.from,
        combine: !!first.combine,
        steps: build([]).steps.map(describe),
        output: first.combine ? 'One new file' : 'Each is saved as a new file',
        build,
      };
    }),
  };
}

/** A request as a form tool, so that files, progress and results work as everywhere else. */
export const commandTool = (c: Command): FormTool => ({
  id: 'command',
  view: 'form',
  name: c.title,
  summary: `${noun[c.kind]} you choose. ${c.combine ? 'They become one new file.' : 'Each is saved as a new file.'}`,
  icon: 'play',
  group: 'Automate',
  aliases: '',
  kinds: c.combine && c.steps[0] === 'Merge' ? ['pdf', 'image'] : [c.kind],
  many: true,
  ordered: c.combine,
  fields: [],
  button: 'Run these steps',
  build: (_, files) => c.build(files),
});
