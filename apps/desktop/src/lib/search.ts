/** What a search box finds: tools by name or need, places, and plain requests typed as words. */
import { understand, type Command } from './commands';
import { directAction } from './navigate';
import { findTools, toolById, type Tool } from './tools';

export type Place = 'settings' | 'updates' | 'history';
export type SearchRow =
  | { key: string; tool: Tool }
  | { key: string; command: Command; option: number }
  | { key: string; place: Place; name: string; summary: string };
export interface SearchResult {
  rows: SearchRow[];
  /** A part that looks like an instruction but isn’t understood. */
  missed: string;
  closest?: boolean;
}

/** The words that carry the meaning, so “sign a contract” and “how do I sign my contract” read the same. */
function plain(query: string): string {
  return query
    .toLowerCase()
    .replace(/[“”"'’.,!?]/g, '')
    .replace(
      /\b(?:please|how (?:do|can) i|can you|i (?:want|need|would like) to|a|an|the|my|this|these|that|some|our|your)\b/g,
      ' ',
    )
    .replace(/\bpdfs\b/g, 'pdf')
    .replace(/\s+/g, ' ')
    .trim();
}

const paper = '(?: (?:pdf|document|documents|file|files|contract|form|letter|page|it))*';
const picture = '(?:picture|pictures|photo|photos|image|images)';
const what = '(?: (?:pdf|file|files|document|documents))*';
const to = (from: string) =>
  new RegExp(`^(?:(?:convert|change|turn|save) )?(?:${from})(?: (?:file|files|document|documents))? (?:to|into|as) (?:a )?pdf$`);
/** Everyday words for what a tool does, where its own words would not find it or would put another one first. */
const meant: [RegExp, string[]][] = [
  [/^(?:fill(?: in| out)?|complete) (?:pdf )?(?:application )?form$/, ['fill-form']],
  [/^(?:convert |turn )?pdf (?:to|into) (?:pictures|images|photos)$/, ['pdf-to-jpg', 'pdf-to-png', 'pdf-to-webp']],
  [/^(?:convert |turn )?pdf (?:to|into) word document$/, ['pdf-to-word']],
  [/^(?:convert )?video (?:to|into) audio$/, ['convert-audio']],
  [/^scann? document$/, ['scan', 'scan-page']],
  [/^(?:failed(?: jobs?)?|running|retry|what[s’']? running|recover failed operation)$/, ['batch']],
  [/^(?:convert )?pdf (?:to|into) (?:spreadsheet|excel|xlsx?)$/, ['pdf-to-excel']],
  [/^scan (?:to|into|as) pdf$/, ['scan', 'images-to-pdf']],
  [/^(?:(?:remove|blur) (?:bg|background)|background removal)$/, ['remove-background']],
  [/^flip pdf$/, ['rotate-pdf']],
  [/^(?:prepare |make )?passport photo$/, ['resize-image', 'prepare-upload', 'remove-background']],
  // A bare “sign” stays with certificates; a drawn or typed signature is offered beside it.
  [new RegExp(`^(?:e-?)?(?:sign|signing)(?: here)?${paper}$|^e-?signature$`), ['sign', 'add-content']],
  [
    new RegExp(`^(?:(?:add|put|draw|insert|place|type) )?(?:signature|initials)(?: (?:on|to|in|into))?${paper}$`),
    ['add-content', 'sign'],
  ],
  [/^(?:digital(?:ly)? sign|certificate sign|sign with (?:certificate|p12|pfx))/, ['sign']],
  [new RegExp(`^(?:rotate|turn|flip) ${picture}$`), ['rotate-image']],
  [/^(?:rotate|turn)(?: (?:pdf|page|pages|document))+$/, ['rotate-pdf']],
  [new RegExp(`^(?:merge|join|combine|put together)(?: (?:two|several|many|multiple))?${what}(?: (?:into|to) one)?$`), ['merge']],
  [new RegExp(`^(?:make )?${picture} smaller$|^(?:compress|shrink|reduce) ${picture}(?: size)?$`), ['compress-image']],
  [/^(?:make )?video smaller$|^(?:shrink|reduce) video(?: size)?$/, ['convert-video']],
  [
    /^(?:make )?(?:(?:pdf|document) )+smaller$|^make smaller (?:pdf|document)$|^(?:compress|shrink|reduce|optimi[sz]e) (?:pdf|document)(?: (?:file|size))*$|^reduce (?:size of )?(?:pdf|document)(?: size)?$/,
    ['compress-pdf'],
  ],
  [
    /^(?:make )?(?:(?:it|file|files|size) )*smaller(?: (?:file|size))?$|^(?:shrink|reduce|lower|compress)(?: (?:file|files))?(?: size)?$|^(?:(?:file|it) )?too (?:big|large)(?: (?:for|to) (?:email|send|upload))?$|^e-?mail(?: size)?$/,
    ['compress-pdf', 'compress-image', 'convert-video'],
  ],
  [new RegExp(`^(?:separate|split|break up|divide)(?: (?:pdf|page|pages|document|file))+$`), ['split', 'extract']],
  [/^(?:delete|remove)(?: (?:blank|empty))? pages?$/, ['remove-pages']],
  [
    new RegExp(
      `^(?:password|(?:add|set|put) password|password protect|lock|encrypt|secure)(?: (?:to|on))?${what}(?: with password)?$`,
    ),
    ['protect'],
  ],
  [new RegExp(`^(?:remove|delete|take off) password(?: (?:from|of))?${what}$`), ['unlock']],
  [to('excel|xlsx?|ods|spreadsheet'), ['sheets-to-pdf']],
  [to('powerpoint|pptx?|odp|slides|presentation'), ['slides-to-pdf']],
  [to('word|docx?|odt|rtf|office|document'), ['office-to-pdf']],
  [to(`${picture}|jpe?gs?|pngs?|heics?|scan|scans`), ['images-to-pdf']],
  [/^(?:convert |change )?(?:pdf )?(?:to|into) word$/, ['pdf-to-word']],
  [new RegExp(`^(?:print|read aloud|read out loud|read out)${what}$`), ['view-pdf']],
  [
    /^(?:screen ?shot|screen capture|snip|capture area|scrolling screen ?shot|record (?:screen|browser|video|tutorial)|screen record(?:ing|er)?|tutorial)$/,
    ['capture'],
  ],
  [new RegExp(`^(?:ocr|make (?:pdf |scan )?searchable)${what}$`), ['ocr']],
  [/^(?:black ?out|censor|hide)(?: (?:text|words?|names?|numbers?))?$/, ['redact']],
  [/^(?:un)?zip(?: (?:file|files))?$/, ['files']],
  [/^(?:add|type|write|put) text(?: (?:to|on|in))?(?: (?:pdf|document|page))?$/, ['add-content']],
  [new RegExp(`^(?:convert|change) ${picture}(?: format)?$`), ['convert']],
  [/^(?:sql|timestamps?|unix time(?:stamp)?)$/, ['developer-tools']],
  [/^(?:pick )?colou?r(?: picker)?$/, ['capture']],
  [/^(?:copy|back ?up)(?: (?:files?|photos?))?(?: (?:to|from))? (?:usb|stick|drive|sd card|card|camera)$/, ['copy-files']],
];

const places: [RegExp, Place, string, string][] = [
  [
    /^(?:settings|preferences|options|appearance|theme|(?:dark|light)(?: (?:mode|theme))?)$/,
    'settings',
    'Settings',
    'Appearance, privacy and shortcuts',
  ],
  [/^(?:updates?|check(?: for)? updates?)$/, 'updates', 'Updates', 'See whether a newer version is out'],
  [/^(?:history|recent(?: files)?)$/, 'history', 'History', 'Files you opened and saved'],
];

/** Tool ids that the words ask for by name of the task, best first. */
function lead(query: string): string[] {
  const direct = directAction(query);
  const q = plain(query);
  return [...(direct ? [direct.tool] : []), ...(q ? meant.filter(([ask]) => ask.test(q)).flatMap(([, ids]) => ids) : [])];
}

/** Only suggestions use approximate spelling. Commands always read the original words. */
function near(a: string, b: string) {
  if (a === b) return true;
  if (a.length < 4 || b.length < 4 || Math.abs(a.length - b.length) > 1 || !/^\p{L}+$/u.test(a)) return false;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  if (a.length !== b.length) return a.slice(i + Number(a.length > b.length)) === b.slice(i + Number(b.length > a.length));
  return a.slice(i + 1) === b.slice(i + 1) || (a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2));
}
const synonyms: Record<string, string> = {
  movie: 'video',
  film: 'video',
  photo: 'image',
  picture: 'image',
  jpeg: 'jpg',
  docx: 'word',
  doc: 'word',
  xls: 'excel',
  ppt: 'powerpoint',
  odp: 'powerpoint',
  xlsx: 'excel',
  pptx: 'powerpoint',
  slide: 'powerpoint',
  presentation: 'powerpoint',
  spreadsheet: 'excel',
  worksheet: 'excel',
  md: 'markdown',
  join: 'merge',
  combine: 'merge',
  append: 'merge',
  stitch: 'merge',
  shrink: 'compress',
  squeeze: 'compress',
  reduce: 'compress',
  smaller: 'compress',
  scanned: 'scan',
  trim: 'crop',
  drop: 'remove',
  erase: 'remove',
  strip: 'remove',
  clear: 'remove',
  delete: 'remove',
  discard: 'remove',
  hide: 'remove',
  rearrange: 'organise',
  reorder: 'organise',
  organize: 'organise',
  scale: 'resize',
  passcode: 'password',
  lock: 'protect',
  encrypt: 'protect',
  differences: 'compare',
  difference: 'compare',
  changed: 'compare',
  reconcile: 'compare',
  match: 'compare',
  verify: 'check',
  validate: 'check',
  autograph: 'signature',
  searchable: 'ocr',
  scanner: 'scan',
  digitise: 'scan',
  sound: 'audio',
  soundtrack: 'audio',
};
const needs: Record<string, string> = {
  'data-studio': 'compare list missing record row excel csv table',
  'convert-audio': 'extract audio from video movie mp3',
  'images-to-pdf': 'image jpg png to pdf',
  'resize-image': 'image size dimension passport',
  'compress-image': 'compress image jpg',
  'image-privacy': 'remove exif gps location camera metadata',
  'remove-background': 'remove background subject cut',
  'crop-image': 'crop edge border image square',
  'number-pages': 'page number footer count',
  'add-content': 'signature initials draw place',
  sign: 'certificate digital p12 pfx',
  'fill-form': 'fill field complete',
  organise: 'page order move rearrange organise',
  'repair-pdf': 'repair damaged broken fix pdf',
  'rotate-pdf': 'rotate degrees clockwise flip turn pdf',
  'rotate-image': 'rotate degrees clockwise flip turn image',
  'markdown-studio': 'edit preview type write markdown',
  'developer-tools': 'json format xml yaml prettify',
  files: 'archive unzip unpack zip folder synchronise',
  capture: 'screenshot screen record',
  ocr: 'recognise text scan',
  extract: 'extract page keep only pull',
  'remove-pages': 'remove page',
  merge: 'merge together one',
  'compress-pdf': 'compress email upload limit',
  compare: 'compare pdf version draft',
  protect: 'password protect',
  check: 'check signature certificate signed',
  scan: 'scan paper',
  convert: 'convert format',
  'pdf-to-excel': 'pdf to excel',
  'pdf-to-word': 'pdf to word',
  'pdf-to-jpg': 'pdf to jpg',
  'pdf-to-text': 'pdf to text txt',
  'sheets-to-pdf': 'excel to pdf',
  'office-to-pdf': 'word to pdf',
  'markdown-to-pdf': 'markdown to pdf readme',
};
const word = (w: string) => (Object.hasOwn(synonyms, w) ? synonyms[w]! : w);
function terms(s: string) {
  return (s.toLowerCase().match(/[a-z0-9]+/g) ?? []).map((x) => word(/[su]s$/.test(x) ? x : x.replace(/(?<=[a-z]{3})s$/, '')));
}
const pictures = new Set(['image', 'jpg', 'png', 'webp', 'avif', 'gif', 'tif', 'tiff', 'bmp', 'ico', 'heic', 'svg']);
const fromPdf: Record<string, string> = {
  word: 'pdf-to-word',
  excel: 'pdf-to-excel',
  powerpoint: 'pdf-to-powerpoint',
  markdown: 'pdf-to-markdown',
  html: 'pdf-to-html',
  csv: 'pdf-to-csv',
  jpg: 'pdf-to-jpg',
  image: 'pdf-to-jpg',
  png: 'pdf-to-png',
  webp: 'pdf-to-webp',
  txt: 'pdf-to-text',
  text: 'pdf-to-text',
};
const toPdf: Record<string, string> = {
  word: 'office-to-pdf',
  rtf: 'office-to-pdf',
  odt: 'office-to-pdf',
  excel: 'sheets-to-pdf',
  ods: 'sheets-to-pdf',
  csv: 'sheets-to-pdf',
  powerpoint: 'slides-to-pdf',
  markdown: 'markdown-to-pdf',
  html: 'text-to-pdf',
  txt: 'text-to-pdf',
  text: 'text-to-pdf',
};
const formats = ['pdf', 'video', 'audio', ...pictures, ...Object.keys(toPdf)];
function formatOf(w: string) {
  if (/^(mp4|mov|mkv|avi|webm|m4v|mpeg|ts|flv)$/.test(w)) return 'video';
  if (/^(mp3|wav|flac|aiff|aac|m4a|ogg|opus)$/.test(w)) return 'audio';
  return formats.includes(w) ? w : undefined;
}
function conflictingFormats(words: string[]) {
  // A size or range can add a second “to” without naming a second destination.
  return words.filter((w, i) => /^(to|into|as)$/.test(w) && formatOf(words[i + 1] ?? '')).length > 1;
}
function conversion(source: string, target: string) {
  if (source === 'pdf') return fromPdf[target];
  if (target === 'pdf') return pictures.has(source) ? 'images-to-pdf' : toPdf[source];
  if (source === 'markdown' && ['word', 'html', 'jpg', 'png'].includes(target)) return 'markdown-to-pdf';
  if (pictures.has(source) && pictures.has(target) && !['heic', 'svg'].includes(target)) return 'convert';
  if ((source === 'video' || source === 'audio') && target === 'audio') return 'convert-audio';
  if (source === 'video' && (target === 'video' || target === 'gif')) return 'convert-video';
  return undefined;
}
/** A format can have a qualifier, as in “PNG images” or “Excel spreadsheet”. */
function oneFormat(side: string[]) {
  const distinct = new Set(side.filter(Boolean));
  if (distinct.size > 1 && side.some((f) => f !== 'image' && pictures.has(f))) distinct.delete('image');
  return distinct.size === 1 ? [...distinct][0] : undefined;
}
let index: { tool: Tool; words: string[] }[] | undefined;
function closest(query: string): Tool[] {
  if (query.length > 240 || /\b(?:7z|rar|url|online|not|never|without|except|don't|https?)\b/i.test(query)) return [];
  // The extension is a clue. A stem like “video” in video.jpg is not.
  const named = query.replace(
    /[\p{L}\d_.-]+\.([a-z0-9]+)\b/giu,
    (name, ext: string) => formatOf(word(ext.toLowerCase())) ?? name,
  );
  const words = terms(plain(named)).map((w) => {
    if (formatOf(w) || w.length < 5) return w;
    const alias = Object.keys(synonyms).find((key) => near(w, key));
    return alias ? word(alias) : w;
  });
  const tokens = words
    .map((w) => formatOf(w) ?? w)
    .filter(
      (w) =>
        !/^([0-9]+|kb|mb|gb|file|document|into|to|from|of|as|on|in|for|by|with|my|and|an|the|make|put|turn|save|export|add|this|some|please|can|i|how|do|is|it|at)$/.test(
          w,
        ),
    );
  if (!tokens.length || tokens.length > 20 || conflictingFormats(words)) return [];
  const suggest = (...ids: string[]) => ids.flatMap((id) => toolById(id) ?? []);
  if (named !== query) {
    const known = lead(named);
    if (known.length) return suggest(...known);
  }
  index ??= findTools('').map((tool) => ({
    tool,
    words: [...new Set(terms([tool.name, tool.aliases, needs[tool.id] ?? ''].join(' ')))],
  }));
  // Only a connector between two formats gives direction. “From PDF to Word”
  // and “Word from PDF” both start with a PDF.
  const direction = words.map((w) => formatOf(w) ?? formats.find((f) => near(w, f)) ?? '');
  const q = direction.filter(Boolean).join(' ');
  const editing = words.some((w) => /^(add|insert|place|write|edit|remove|redact|replace|blur|highlight|search|find)$/.test(w));
  if (tokens.includes('pdf') && tokens.includes('word') && tokens.some((t) => /^(search|find|locate)$/.test(t)))
    return suggest('view-pdf');
  if (tokens.includes('pdf') && tokens.includes('text') && tokens.includes('remove')) return suggest('redact');
  if (tokens.includes('pdf') && tokens.includes('image') && tokens.includes('extract')) return suggest('extract-images');
  if (!editing) {
    const first = direction.findIndex(Boolean);
    const last = direction.findLastIndex(Boolean);
    const link = words.findIndex((w, i) => first >= 0 && first < i && i < last && /^(to|into|as|in|out)$/.test(w));
    const split = link >= 0 ? link : words.indexOf('from');
    if (first >= 0 && first < split && split < last) {
      const left = oneFormat(direction.slice(0, split));
      const right = oneFormat(direction.slice(split + 1));
      if (!left || !right) return [];
      const id = ['from', 'out'].includes(words[split]!) ? conversion(right, left) : conversion(left, right);
      return id ? suggest(id) : [];
    }
  }
  if (tokens.includes('markdown') && tokens.some((t) => /^(preview|edit|write|type)$/.test(t))) return suggest('markdown-studio');
  if (tokens.includes('pdf') && tokens.some((t) => /^(edit|modify|rewrite)$/.test(t)))
    return suggest(tokens.includes('find') || tokens.includes('compare') ? 'compare' : 'edit-pdf');
  if (tokens.includes('ocr') || tokens.some((t) => /^recogni[sz]e$/.test(t))) return suggest('ocr');
  if (!editing && q === 'image pdf') return suggest('images-to-pdf');
  if (q === 'pdf' && tokens.includes('one') && /\b(together|into|in)\b/i.test(query)) return suggest('merge');
  if (tokens.includes('sing')) return suggest('add-content', 'sign');
  if (tokens.includes('scan') && !tokens.includes('image') && !editing) return suggest('scan');
  const picture = tokens.some((w) => pictures.has(w));
  if (
    tokens.some((t) => near(t, 'compress')) ||
    tokens.includes('limit') ||
    (/\d\s*[kmg]i?b\b/i.test(query) &&
      (picture || tokens.includes('pdf') || tokens.includes('video') || tokens.includes('audio')))
  )
    return suggest(
      tokens.includes('video')
        ? 'convert-video'
        : tokens.includes('audio')
          ? 'convert-audio'
          : picture
            ? 'compress-image'
            : 'compress-pdf',
    );
  if (tokens.includes('page') && tokens.includes('pdf') && /\b(save|keep|take|pull|copy)\b/i.test(query) && /\d/.test(query))
    return suggest('extract');
  if (picture && tokens.some((t) => t === 'size' || near(t, 'resize') || /^re[sz]i[sz]e$/.test(t)))
    return suggest('resize-image');
  if (tokens.includes('pdf') && tokens.some((t) => near(t, 'extract')) && tokens.includes('text')) return suggest('pdf-to-text');
  if (q === 'excel' && /\b(to|into)\b/i.test(query)) return suggest('pdf-to-excel');
  if (/\bconver[t]? pdf$/i.test(query)) return suggest('pdf-to-word', 'pdf-to-excel', 'pdf-to-jpg');
  if (tokens.includes('pdf') && tokens.some((w) => near(w, 'merge'))) return suggest('merge');
  const matches = index
    .map(({ tool, words }) => {
      if (picture && !tool.kinds.includes('image') && !['image', 'page'].includes(tool.view)) return { tool, score: 0 };
      if (tokens.includes('pdf') && !tool.kinds.includes('pdf') && !['document', 'page'].includes(tool.view))
        return { tool, score: 0 };
      let score = 0,
        meaning = false;
      for (const token of tokens) {
        const t = pictures.has(token) ? 'image' : token;
        const weight = words.includes(t) ? 3 : words.some((x) => near(t, x)) ? 2 : 0;
        if (!weight) continue;
        if (/^(pdf|image|page|video|audio|size|one|two|text)$/.test(t)) {
          score += 1;
          continue;
        }
        meaning = true;
        score += weight + (terms(needs[tool.id] ?? '').some((x) => near(t, x)) ? 3 : 0);
      }
      return { tool, score: meaning ? score : 0 };
    })
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score);
  return matches.slice(0, 3).map((r) => r.tool);
}
export function visualRequest(query: string) {
  return /\b(signature|initials|autograph)\b/.test(plain(query)) && !/\b(digital|certificate|verify|check)\b/.test(plain(query));
}
export function runningRequest(query: string) {
  return /^(?:failed(?: jobs?)?|running|retry|whats running|recover failed operation)$/.test(plain(query));
}
/** Every tool a search means, in the order every search box shows them. */
function ordinary(query: string): Tool[] {
  if (!query.trim()) return findTools('');
  let found = findTools(query);
  if (!found.length && plain(query)) found = findTools(plain(query));
  const first = lead(query).flatMap((id) => toolById(id) ?? []);
  const exact = found.filter((t) => t.name.toLowerCase() === query.trim().toLowerCase());
  if (!exact.length && found.length && !first.length) {
    // All-words matches can put the same two formats in the opposite order.
    // Only override them for an explicit source and destination.
    const words = terms(plain(query));
    if (conflictingFormats(words)) return [];
    const pair = /^(?:(?:convert|turn|change|export|save|make) )?(?:from )?(\w+) (to|into|as|from) (\w+)$/.exec(words.join(' '));
    if (pair) {
      const a = formatOf(pair[1]!),
        b = formatOf(pair[3]!);
      if (a && b) {
        const route = pair[2] === 'from' ? conversion(b, a) : conversion(a, b);
        const tool = route && toolById(route);
        return tool ? [tool] : [];
      }
    }
  }
  return [...new Set([...exact, ...first, ...found])];
}
export function catalogue(query: string) {
  const list = ordinary(query);
  const tools = list.length ? list : closest(query);
  return { tools, closest: !list.length && !!tools.length };
}
export function searchTools(query: string): Tool[] {
  return catalogue(query).tools;
}

/** A tool whose name is being typed comes first, then what the words ask for. */
export function findAnything(query: string, installed: string[] = [], usual: string[] = installed): SearchResult {
  const typed = query.trim().toLowerCase(),
    led = new Set(lead(query)).size;
  const tools: SearchRow[] = ordinary(query).map((tool) => ({ key: tool.id, tool }));
  const reading = understand(query, installed, usual);
  const asked: SearchRow[] = reading.commands.map((command, option) => ({ key: `ask-${option}`, command, option }));
  const there: SearchRow[] = places
    .filter(([ask]) => ask.test(plain(query)))
    .map(([, place, name, summary]) => ({ key: place, place, name, summary }));
  const first = tools[0];
  const named = !!typed && !!first && 'tool' in first && first.tool.name.toLowerCase().startsWith(typed);
  // One word is a search. Steps to run come first only for a request that says more.
  const rows =
    named || (!typed.includes(' ') && tools.length)
      ? [...tools, ...asked]
      : led
        ? [...tools.slice(0, led), ...asked, ...tools.slice(led)]
        : [...asked, ...tools];
  // Words that name a tool are a search that succeeded, not an instruction that failed.
  if (!rows.length && !there.length) {
    const related = closest(query);
    if (related.length) return { rows: related.map((tool) => ({ key: tool.id, tool })), closest: true, missed: reading.missed };
  }
  return { rows: [...there, ...rows], missed: tools.length || there.length ? '' : reading.missed };
}
