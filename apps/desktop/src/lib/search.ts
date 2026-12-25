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

/** Every tool a search means, in the order every search box shows them. */
export function searchTools(query: string): Tool[] {
  if (!query.trim()) return findTools('');
  let found = findTools(query);
  if (!found.length && plain(query)) found = findTools(plain(query));
  const first = lead(query).flatMap((id) => toolById(id) ?? []);
  return [...new Set([...first, ...found])];
}

/** A tool whose name is being typed comes first, then what the words ask for. */
export function findAnything(query: string, installed: string[] = [], usual: string[] = installed): SearchResult {
  const typed = query.trim().toLowerCase(),
    led = new Set(lead(query)).size;
  const tools: SearchRow[] = searchTools(query).map((tool) => ({ key: tool.id, tool }));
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
  return { rows: [...there, ...rows], missed: tools.length || there.length ? '' : reading.missed };
}
