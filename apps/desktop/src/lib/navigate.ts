/** Where a tool opens. Pure decisions so Home, search and the palette share one route. */

export type RouteValues = Record<string, string>;

export const PRIMARY = ['home', 'tools', 'batch', 'history', 'settings'] as const;

/** Shortcuts that were always in the sidebar. Missing settings keep this order. */
export const WORKSPACE_PINS = ['markdown-studio', 'data-studio', 'capture', 'files', 'developer-tools'] as const;

/** Home shortcuts already shipped. Existing profiles keep this order. */
export const KEPT_HOME = [
  'edit-pdf',
  'compress-pdf',
  'merge',
  'split',
  'organise',
  'pdf-to-word',
  'pdf-to-excel',
  'compare',
] as const;

/** Home shortcuts for a profile created after this navigation change. */
export const FRESH_HOME = [
  'edit-pdf',
  'fill-form',
  'compress-pdf',
  'convert',
  'merge',
  'scan',
  'resize-image',
  'markdown-studio',
] as const;

export type Family = 'PDF' | 'Image' | 'Media' | 'Markdown' | 'Data' | 'Files' | 'Capture' | 'Developer' | 'Batch';

const PDF_MODES = new Set(['view', 'edit', 'add', 'annotate', 'form', 'redact', 'pages']);

export function isPdfMode(mode: string): boolean {
  return PDF_MODES.has(mode);
}

/** Display filter. The original eight groups stay on each tool for lookup. */
export function familyOf(id: string, group: string): Family {
  if (id === 'data-studio' || id === 'tables' || id === 'pdf-to-excel' || id === 'pdf-to-csv') return 'Data';
  if (id === 'files' || id === 'copy-files') return 'Files';
  if (id === 'capture') return 'Capture';
  if (id === 'developer-tools') return 'Developer';
  if (id === 'batch') return 'Batch';
  if (id === 'markdown-studio' || id === 'markdown-to-pdf' || id === 'pdf-to-markdown') return 'Markdown';
  if (group === 'Video Tools' || group === 'Audio Tools' || id === 'repair-media') return 'Media';
  if (group === 'Images' || id.endsWith('-image') || id === 'remove-background' || id === 'restore') return 'Image';
  return 'PDF';
}

export interface DocRef {
  id: string;
  handle: string;
  type: string;
}

export interface OpenContext {
  active: { kind: string; id: string; handle?: string; type?: string } | null;
  /** Document the person left when opening Home or All Tools. */
  origin: DocRef | null;
  /** True only while Home or All Tools is showing that document by name. */
  offerCurrent: boolean;
  documents: DocRef[];
  /** Empty when the person has not chosen files. A drop or picker sets this. */
  files: { handle: string }[];
  /** A password or close question is in front. Do not move the document. */
  held: boolean;
}

export type Decision =
  | { do: 'batch' }
  | { do: 'switch'; tabId: string; mode: string }
  | { do: 'pick' }
  | { do: 'open-files'; mode: string }
  | { do: 'stay' }
  | { do: 'tool'; filesFrom?: string };

const fits = (view: string, type: string | undefined) =>
  (view === 'document' && type === 'pdf') || (view === 'image' && type === 'image');

/**
 * Chooses a destination. An explicit file wins. Otherwise the active document,
 * then the document named on Home, then a picker. Handles match, never names.
 */
export function decideOpen(tool: { view: string; mode?: string; panel?: string; kinds?: string[] }, ctx: OpenContext): Decision {
  if (ctx.held) return { do: 'stay' };
  if (tool.view === 'batch') return { do: 'batch' };
  const mode = tool.view === 'document' ? tool.mode : tool.view === 'image' ? tool.panel : '';
  if (mode) {
    if (ctx.files.length === 1) {
      const same = ctx.documents.find((d) => d.handle && d.handle === ctx.files[0]?.handle && fits(tool.view, d.type));
      if (same && mode) return { do: 'switch', tabId: same.id, mode };
      return { do: 'open-files', mode };
    }
    if (ctx.files.length > 1) return { do: 'open-files', mode };
    const activeFits = ctx.active?.kind === 'document' && fits(tool.view, ctx.active.type);
    if (activeFits && ctx.active && mode) return { do: 'switch', tabId: ctx.active.id, mode };
    if (ctx.offerCurrent && ctx.origin && fits(tool.view, ctx.origin.type) && mode)
      return { do: 'switch', tabId: ctx.origin.id, mode };
    return { do: 'pick' };
  }
  if (
    !ctx.files.length &&
    ctx.offerCurrent &&
    ctx.origin &&
    tool.kinds?.includes(ctx.origin.type === 'pdf' ? 'pdf' : ctx.origin.type)
  )
    return { do: 'tool', filesFrom: ctx.origin.id };
  if (
    !ctx.files.length &&
    ctx.active?.kind === 'document' &&
    ctx.active.handle &&
    tool.kinds?.includes(ctx.active.type === 'pdf' ? 'pdf' : (ctx.active.type ?? ''))
  )
    return { do: 'tool', filesFrom: ctx.active.id };
  return { do: 'tool' };
}

const DIRECT: { phrase: string; tool: string; values: RouteValues }[] = [
  { phrase: 'email sandbox', tool: 'developer-tools', values: { utility: 'email' } },
  { phrase: 'make a zip', tool: 'files', values: { section: 'archives' } },
  { phrase: 'archives', tool: 'files', values: { section: 'archives' } },
  { phrase: 'compare folders', tool: 'files', values: { section: 'compare-folders' } },
  { phrase: 'sync folders', tool: 'files', values: { section: 'sync' } },
  { phrase: 'batch rename', tool: 'files', values: { section: 'rename' } },
  { phrase: 'offline transfer', tool: 'files', values: { section: 'transfer-manifest' } },
  ...['structured data', 'json studio', 'json validator'].map((phrase) => ({
    phrase,
    tool: 'developer-tools' as const,
    values: { utility: 'structured' },
  })),
  ...['json diff', 'compare json'].map((phrase) => ({
    phrase,
    tool: 'developer-tools',
    values: { utility: 'structured', studio: 'compare' },
  })),
  ...['code from json', 'json to typescript'].map((phrase) => ({
    phrase,
    tool: 'developer-tools' as const,
    values: { utility: 'codegen' },
  })),
  { phrase: 'format json', tool: 'developer-tools', values: { utility: 'structured' } },
  { phrase: 'json formatter', tool: 'developer-tools', values: { utility: 'structured' } },
  { phrase: 'qr code', tool: 'developer-tools', values: { utility: 'codes' } },
  { phrase: 'qr', tool: 'developer-tools', values: { utility: 'codes' } },
  { phrase: 'barcode', tool: 'developer-tools', values: { utility: 'codes' } },
];

/** A search that names a panel inside a workspace, rather than a whole tool. */
export function directAction(query: string): { tool: string; values: RouteValues } | null {
  const q = query.trim().toLowerCase();
  if (!q) return null;
  const hits = DIRECT.filter((d) => q === d.phrase || (d.phrase.includes(' ') && q.includes(d.phrase)));
  hits.sort((a, b) => b.phrase.length - a.phrase.length);
  const hit = hits[0];
  return hit ? { tool: hit.tool, values: { ...hit.values } } : null;
}

/** The open document as a job input. The handle is the session, so unsaved edits are included. */
export function carriedFile<I>(doc: { handle: string; name: string; bytes: number; info: I }): {
  handle: string;
  revision: string;
  name: string;
  bytes: number;
  info: I;
  error: null;
} {
  return { handle: doc.handle, revision: '', name: doc.name, bytes: doc.bytes, info: doc.info, error: null };
}

/**
 * Certificate signing. An empty string means the person may sign.
 * A changed revision or a closed document must be confirmed again.
 */
export function signAllowed(state: {
  confirmed: boolean;
  accepted: number | null;
  current: number | null;
  closed: boolean;
}): string {
  if (state.closed) return 'The document was closed. Open it again before signing. Nothing was signed.';
  if (state.accepted !== null && state.current !== state.accepted)
    return 'The document changed. Check it again, then confirm the signature.';
  if (!state.confirmed) return 'Confirm this version before signing.';
  return '';
}

/** Keep a draft the person already started. Incoming files fill an empty list only. */
export function keepDraft<T>(current: T[], incoming: T[] | undefined): T[] {
  if (current.length || !incoming?.length) return current;
  return incoming.slice();
}
