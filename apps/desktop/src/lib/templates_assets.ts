/** Pure types and helpers for offline template batch generation (T01-T03) and visual asset packs (I01-I03). */

/* ─────────────────────────── T01-T03: Templates & Batch Generation ─────────────────────────── */

export type TemplateFieldKind = 'text' | 'number' | 'currency' | 'date' | 'image' | 'qr' | 'barcode';

export interface TemplateField {
  name: string;
  label: string;
  kind: TemplateFieldKind;
  required?: boolean;
  format?: string;
  fallback?: string;
}

export type TemplatePaperSize = 'a4' | 'letter' | 'legal' | 'a3' | 'a5' | 'square';
export type TemplateOrientation = 'portrait' | 'landscape';
export type PageNumberFormat = 'page_of_total' | 'page_only';

export interface TemplateMarginsMm {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export interface TemplatePageSettings {
  paper: TemplatePaperSize;
  orientation: TemplateOrientation;
  marginsMm: TemplateMarginsMm;
  pageNumbers: boolean;
  pageNumberFormat: PageNumberFormat;
}

export interface DocumentTemplate {
  id: string;
  name: string;
  markdown: string;
  fields: TemplateField[];
  page: TemplatePageSettings;
}

export type RecordWarningCode =
  'missing_field' | 'missing_image' | 'overflow' | 'font_fallback' | 'invalid_code' | 'script_rejected';

export interface RecordWarning {
  code: RecordWarningCode;
  field?: string;
  message: string;
  severity: 'warning' | 'error';
}

export type RecordPreviewStatus = 'ok' | 'warning' | 'failed';

export interface RecordPreview {
  rowIndex: number;
  outputName: string;
  status: RecordPreviewStatus;
  warnings: RecordWarning[];
  renderedSnippet?: string;
  error?: string;
}

export type BatchOutputMode = 'individual' | 'combined';

export interface BatchRunSummary {
  total: number;
  succeeded: number;
  warned: number;
  failed: number;
  outputMode: BatchOutputMode;
  rerunOnlyFailed: boolean;
}

export interface TemplateFieldSnippet {
  kind: TemplateFieldKind;
  label: string;
  token: string;
  description: string;
}

export const TEMPLATE_FIELD_PALETTE: ReadonlyArray<TemplateFieldSnippet> = [
  { kind: 'text', label: 'Text', token: '{{recipient_name}}', description: 'Plain text placeholder' },
  { kind: 'number', label: 'Number', token: '{{quantity | number}}', description: 'Formatted number' },
  { kind: 'currency', label: 'Currency', token: '{{amount | currency}}', description: 'Monetary amount' },
  { kind: 'date', label: 'Date', token: '{{issue_date | date}}', description: 'Formatted calendar date' },
  { kind: 'image', label: 'Image', token: '{{image:company_logo}}', description: 'Embedded local picture' },
  { kind: 'qr', label: 'QR code', token: '{{qr:verify_code}}', description: 'Declarative QR matrix' },
  { kind: 'barcode', label: 'Barcode', token: '{{barcode:reference_id}}', description: 'Declarative Code-128 barcode' },
];

export const OPTIONAL_SECTION_SNIPPET = '\n{{#if discount_note}}\n> **Note:** {{discount_note}}\n{{/if}}\n';

export const REPEATED_TABLE_SNIPPET =
  '\n| Item | Qty | Total |\n| --- | ---: | ---: |\n{{#each line_items}}\n| {{item_name}} | {{item_qty}} | {{item_total | currency}} |\n{{/each}}\n';

const RESERVED_TEMPLATE_TOKENS = new Set(['else', 'this', 'page', 'pages', 'index']);

const SCRIPT_REJECTION_PATTERNS: ReadonlyArray<{ pattern: RegExp; reason: string }> = [
  { pattern: /<\s*\/?\s*script\b/i, reason: 'Script tags are not permitted in templates.' },
  { pattern: /\bjavascript\s*:/i, reason: 'JavaScript URLs are not permitted in templates.' },
  { pattern: /\bvbscript\s*:/i, reason: 'VBScript URLs are not permitted in templates.' },
  { pattern: /\bdata\s*:\s*text\/html/i, reason: 'Executable HTML data URIs are not permitted.' },
  { pattern: /<[^>]+\bon[a-z]+\s*=/i, reason: 'Inline HTML event handlers are not permitted.' },
  { pattern: /<\s*(iframe|object|embed|applet)\b/i, reason: 'Embedded active elements are not permitted.' },
  { pattern: /\{\{\s*#?\s*(eval|function|script)\b/i, reason: 'Executable template directives are not permitted.' },
];

export function defaultDocumentTemplate(): DocumentTemplate {
  return {
    id: 'tpl-invoice-1',
    name: 'Invoice summary',
    markdown: [
      '# Invoice {{invoice_number}}',
      '',
      'Prepared for **{{customer_name}}** on {{issue_date | date}}.',
      '',
      '{{image:header_logo}}',
      '',
      'Amount due: **{{total_amount | currency}}**',
      '',
      '{{#if notes}}',
      'Notes: {{notes}}',
      '{{/if}}',
      '',
      'Verification code: {{qr:verify_token}}',
    ].join('\n'),
    fields: [
      { name: 'invoice_number', label: 'Invoice number', kind: 'text', required: true },
      { name: 'customer_name', label: 'Customer name', kind: 'text', required: true },
      { name: 'issue_date', label: 'Issue date', kind: 'date', required: true, format: 'YYYY-MM-DD' },
      { name: 'header_logo', label: 'Header logo', kind: 'image', required: false },
      { name: 'total_amount', label: 'Total amount', kind: 'currency', required: true, format: 'USD' },
      { name: 'notes', label: 'Notes', kind: 'text', required: false },
      { name: 'verify_token', label: 'Verification token', kind: 'qr', required: false },
    ],
    page: {
      paper: 'a4',
      orientation: 'portrait',
      marginsMm: { top: 20, right: 20, bottom: 20, left: 20 },
      pageNumbers: true,
      pageNumberFormat: 'page_of_total',
    },
  };
}

/** Check template text for any disallowed script tags or executable directives. */
export function validateTemplateSafety(markdown: string): { safe: boolean; rejected: boolean; reasons: string[] } {
  const reasons: string[] = [];
  for (const rule of SCRIPT_REJECTION_PATTERNS) {
    if (rule.pattern.test(markdown)) {
      reasons.push(rule.reason);
    }
  }
  return {
    safe: reasons.length === 0,
    rejected: reasons.length > 0,
    reasons,
  };
}

/** Return true when template markdown contains disallowed script tags or active script constructs. */
export function rejectsScriptTags(markdown: string): boolean {
  return validateTemplateSafety(markdown).rejected;
}

/** Extract unique declarative placeholder names from Markdown template syntax. */
export function extractTemplatePlaceholders(markdown: string): string[] {
  const seen = new Set<string>();
  const ordered: string[] = [];
  const tokenPattern = /\{\{\s*([^{}]+?)\s*\}\}/g;

  for (const match of markdown.matchAll(tokenPattern)) {
    const raw = (match[1] ?? '').trim();
    if (!raw || raw.startsWith('/') || raw.startsWith('!')) continue;

    let candidate = raw;
    if (candidate.startsWith('#')) {
      const blockMatch = /^#(?:if|unless|each)\s+([A-Za-z_][A-Za-z0-9_.-]*)/.exec(candidate);
      if (!blockMatch || !blockMatch[1]) continue;
      candidate = blockMatch[1];
    } else {
      const prefixed = /^(?:image|qr|barcode)\s*:\s*([A-Za-z_][A-Za-z0-9_.-]*)/i.exec(candidate);
      if (prefixed && prefixed[1]) {
        candidate = prefixed[1];
      } else {
        // Strip optional pipe formatter such as `{{amount | currency}}`.
        candidate = (candidate.split('|')[0] ?? '').trim();
      }
    }

    if (candidate.startsWith('@')) continue;
    if (!/^[A-Za-z_][A-Za-z0-9_.-]*$/.test(candidate)) continue;
    if (RESERVED_TEMPLATE_TOKENS.has(candidate.toLowerCase())) continue;

    if (!seen.has(candidate)) {
      seen.add(candidate);
      ordered.push(candidate);
    }
  }

  return ordered;
}

/** Infer a default field kind from a placeholder token in markdown. */
export function inferFieldKind(markdown: string, name: string): TemplateFieldKind {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  if (new RegExp(`\\{\\{\\s*image\\s*:\\s*${escaped}\\b`, 'i').test(markdown)) return 'image';
  if (new RegExp(`\\{\\{\\s*qr\\s*:\\s*${escaped}\\b`, 'i').test(markdown)) return 'qr';
  if (new RegExp(`\\{\\{\\s*barcode\\s*:\\s*${escaped}\\b`, 'i').test(markdown)) return 'barcode';
  if (new RegExp(`\\{\\{\\s*${escaped}\\s*\\|\\s*currency\\b`, 'i').test(markdown)) return 'currency';
  if (new RegExp(`\\{\\{\\s*${escaped}\\s*\\|\\s*number\\b`, 'i').test(markdown)) return 'number';
  if (new RegExp(`\\{\\{\\s*${escaped}\\s*\\|\\s*date\\b`, 'i').test(markdown)) return 'date';
  return 'text';
}

/** Sanitize a single filename component so it never contains path traversal or invalid characters. */
export function sanitizeFilenamePart(raw: string): string {
  const withoutTraversal = raw.replace(/\.\.+/g, '-');
  const cleaned = withoutTraversal
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, '-')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/^[.-]+|[.-]+$/g, '');
  return cleaned.slice(0, 120);
}

function splitNameExtension(filename: string): { stem: string; ext: string } {
  const safe = sanitizeFilenamePart(filename);
  if (!safe) return { stem: 'document', ext: '' };
  const dot = safe.lastIndexOf('.');
  if (dot <= 0 || dot === safe.length - 1) {
    return { stem: safe, ext: '' };
  }
  const stem = sanitizeFilenamePart(safe.slice(0, dot)) || 'document';
  const ext = safe.slice(dot);
  return { stem, ext };
}

/** Deduplicate a list of display/output filenames safely and deterministically (case-insensitive). */
export function deduplicateOutputNames(names: string[]): string[] {
  const used = new Set<string>();
  const result: string[] = [];

  for (const raw of names) {
    const { stem, ext } = splitNameExtension(raw);
    let candidate = `${stem}${ext}`;
    let suffix = 2;
    while (used.has(candidate.toLowerCase())) {
      candidate = `${stem}-${suffix}${ext}`;
      suffix += 1;
    }
    used.add(candidate.toLowerCase());
    result.push(candidate);
  }

  return result;
}

/** Build a safe output filename from a pattern such as `{{invoice_number}}-{{customer_name}}.pdf`. */
export function buildBatchFilename(pattern: string, values: Record<string, string>, rowIndex: number): string {
  const template = pattern.trim() || 'document-{{row}}.pdf';
  const filled = template.replace(/\{\{\s*([A-Za-z0-9_.-]+)\s*\}\}/g, (_, key: string) => {
    if (key === 'row' || key === 'index') return String(rowIndex + 1);
    return values[key] ?? '';
  });
  const sanitized = sanitizeFilenamePart(filled) || `document-${rowIndex + 1}`;
  return sanitized.toLowerCase().endsWith('.pdf') ? sanitized : `${sanitized}.pdf`;
}

/** Return sorted unique row indices of records that failed and should be included in a failure-only rerun. */
export function failedRowIndices(previews: RecordPreview[]): number[] {
  const indices = new Set<number>();
  for (const item of previews) {
    const hasErrorWarning = item.warnings.some((w) => w.severity === 'error');
    if (item.status === 'failed' || hasErrorWarning || Boolean(item.error)) {
      indices.add(item.rowIndex);
    }
  }
  return Array.from(indices).sort((a, b) => a - b);
}

/** Check whether text likely requires non-Latin font fallback beyond basic embedded Latin glyphs. */
function needsFontFallback(text: string): boolean {
  // Detects CJK, Arabic, Hebrew, Cyrillic, Devanagari, or astral-plane emoji symbols.
  return /[\u0400-\u052F\u0590-\u06FF\u0900-\u097F\u3040-\u30FF\u4E00-\u9FFF\uAC00-\uD7AF]|[\uD800-\uDBFF][\uDC00-\uDFFF]/.test(
    text,
  );
}

/** Evaluate per-record previews, warnings, and deduplicated filenames for a batch. */
export function evaluateRecordPreviews(
  template: DocumentTemplate,
  rows: ReadonlyArray<Record<string, string>>,
  columnMap: Record<string, string>,
  filenamePattern: string,
  availableImages: ReadonlyArray<string> = [],
): RecordPreview[] {
  const safety = validateTemplateSafety(template.markdown);
  const placeholders = extractTemplatePlaceholders(template.markdown);
  const fieldByName = new Map(template.fields.map((f) => [f.name, f]));
  const imageSet = new Set(availableImages.map((item) => item.toLowerCase()));

  const rawNames: string[] = [];
  const resolvedValuesPerRow: Array<Record<string, string>> = [];

  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i] ?? {};
    const resolved: Record<string, string> = {};
    for (const placeholder of placeholders) {
      const mappedColumn = columnMap[placeholder] ?? placeholder;
      const cell = row[mappedColumn] ?? '';
      resolved[placeholder] = cell.trim();
    }
    resolvedValuesPerRow.push(resolved);
    rawNames.push(buildBatchFilename(filenamePattern, { ...row, ...resolved }, i));
  }

  const uniqueNames = deduplicateOutputNames(rawNames);

  return rows.map((_, rowIndex) => {
    const resolved = resolvedValuesPerRow[rowIndex] ?? {};
    const outputName = uniqueNames[rowIndex] ?? `document-${rowIndex + 1}.pdf`;
    const warnings: RecordWarning[] = [];

    if (safety.rejected) {
      for (const reason of safety.reasons) {
        warnings.push({ code: 'script_rejected', message: reason, severity: 'error' });
      }
    }

    for (const placeholder of placeholders) {
      const field = fieldByName.get(placeholder);
      const kind = field?.kind ?? inferFieldKind(template.markdown, placeholder);
      const value = resolved[placeholder] ?? '';

      if (!value) {
        if (field?.required) {
          warnings.push({
            code: 'missing_field',
            field: placeholder,
            message: `Required field "${placeholder}" is empty.`,
            severity: 'error',
          });
        } else {
          warnings.push({
            code: 'missing_field',
            field: placeholder,
            message: `Optional field "${placeholder}" is empty.`,
            severity: 'warning',
          });
        }
        continue;
      }

      if (kind === 'image' && imageSet.size > 0 && !imageSet.has(value.toLowerCase())) {
        warnings.push({
          code: 'missing_image',
          field: placeholder,
          message: `Image "${value}" for "${placeholder}" was not attached.`,
          severity: 'error',
        });
      }

      if ((kind === 'qr' || kind === 'barcode') && value.length > 256) {
        warnings.push({
          code: 'invalid_code',
          field: placeholder,
          message: `Value for ${kind.toUpperCase()} "${placeholder}" exceeds 256 characters.`,
          severity: 'error',
        });
      }

      if (value.length > 160 || /\S{48,}/.test(value)) {
        warnings.push({
          code: 'overflow',
          field: placeholder,
          message: `Value in "${placeholder}" may overflow a narrow line or table cell.`,
          severity: 'warning',
        });
      }

      if (needsFontFallback(value)) {
        warnings.push({
          code: 'font_fallback',
          field: placeholder,
          message: `Characters in "${placeholder}" will use a fallback font if missing from the base font.`,
          severity: 'warning',
        });
      }
    }

    const renderedSnippet = template.markdown
      .replace(
        /\{\{\s*(?:(?:image|qr|barcode)\s*:\s*)?([A-Za-z_][A-Za-z0-9_.-]*)(?:\s*\|[^}]+)?\s*\}\}/g,
        (full, key: string) => {
          if (key in resolved) {
            return resolved[key] || `[missing:${key}]`;
          }
          return full;
        },
      )
      .slice(0, 260);

    const hasError = warnings.some((w) => w.severity === 'error');
    const status: RecordPreviewStatus = hasError ? 'failed' : warnings.length > 0 ? 'warning' : 'ok';

    return {
      rowIndex,
      outputName,
      status,
      warnings,
      renderedSnippet,
      error: hasError ? warnings.find((w) => w.severity === 'error')?.message : undefined,
    };
  });
}

/** Parse pasted CSV or JSON array of objects into tabular columns and string rows. */
export function parseTabularText(
  content: string,
  format: 'csv' | 'json',
): { columns: string[]; rows: Record<string, string>[]; error?: string } {
  const trimmed = content.trim();
  if (!trimmed) return { columns: [], rows: [] };

  if (format === 'json') {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (!Array.isArray(parsed)) {
        return { columns: [], rows: [], error: 'JSON data must be an array of record objects.' };
      }
      const colSet = new Set<string>();
      const rows: Record<string, string>[] = [];
      for (const entry of parsed) {
        if (typeof entry !== 'object' || entry === null || Array.isArray(entry)) continue;
        const record: Record<string, string> = {};
        for (const [k, v] of Object.entries(entry as Record<string, unknown>)) {
          colSet.add(k);
          record[k] = v === null || v === undefined ? '' : String(v);
        }
        rows.push(record);
      }
      return { columns: Array.from(colSet), rows };
    } catch {
      return { columns: [], rows: [], error: 'Could not read JSON. Check brackets and quotes.' };
    }
  }

  const lines = trimmed.split(/\r?\n/).filter((line) => line.trim().length > 0);
  if (lines.length === 0) return { columns: [], rows: [] };
  const parseCsvLine = (line: string): string[] => {
    const cells: string[] = [];
    let current = '';
    let inQuotes = false;
    for (let i = 0; i < line.length; i += 1) {
      const ch = line[i] ?? '';
      if (ch === '"') {
        if (inQuotes && line[i + 1] === '"') {
          current += '"';
          i += 1;
        } else {
          inQuotes = !inQuotes;
        }
      } else if (ch === ',' && !inQuotes) {
        cells.push(current.trim());
        current = '';
      } else {
        current += ch;
      }
    }
    cells.push(current.trim());
    return cells;
  };

  const columns = parseCsvLine(lines[0] ?? '').filter(Boolean);
  const rows: Record<string, string>[] = [];
  for (let i = 1; i < lines.length; i += 1) {
    const values = parseCsvLine(lines[i] ?? '');
    const row: Record<string, string> = {};
    columns.forEach((col, colIndex) => {
      row[col] = values[colIndex] ?? '';
    });
    rows.push(row);
  }
  return { columns, rows };
}

/* ─────────────────────────── I01-I03: Visual Assets & Profiles ─────────────────────────── */

export type IconMaskShape = 'none' | 'circle' | 'rounded' | 'squircle';

export interface IconPackTargets {
  favicon: boolean;
  ico: boolean;
  icns: boolean;
  ios: boolean;
  androidAdaptive: boolean;
  pwa: boolean;
}

export interface IconPackOptions {
  baseName: string;
  paddingPercent: number;
  maskShape: IconMaskShape;
  preserveTransparency: boolean;
  backgroundColour: string;
  showSafeAreaGuide: boolean;
  targets: IconPackTargets;
}

export type WebImageFormat = 'webp' | 'avif' | 'jpeg' | 'png';
export type PixelDensity = 1 | 2 | 3;

export interface WebBundleOptions {
  baseName: string;
  widths: number[];
  densities: PixelDensity[];
  formats: WebImageFormat[];
  quality: number;
  aspectRatio?: number;
  includeThumbnail: boolean;
  includeSocialOg: boolean;
  includePrintPhoto: boolean;
  includeHtmlSrcset: boolean;
  includeCssPalette: boolean;
}

export type AssetExportMode = 'folder' | 'zip';

export interface AssetProfile {
  version: 1;
  name: string;
  iconPack: IconPackOptions;
  webBundle: WebBundleOptions;
  exportMode: AssetExportMode;
}

export type AssetVariantFormat = 'png' | 'ico' | 'icns' | 'webp' | 'avif' | 'jpeg' | 'json' | 'html' | 'css';

export interface AssetVariantPreview {
  id: string;
  filename: string;
  target: string;
  format: AssetVariantFormat;
  width: number;
  height: number;
  scale?: PixelDensity;
  note?: string;
}

export interface AssetManifestVariant {
  id: string;
  filename: string;
  target: string;
  format: AssetVariantFormat;
  width: number;
  height: number;
  status: 'ok' | 'failed' | 'skipped';
  bytes?: number;
  error?: string;
}

export interface AssetManifest {
  version: 1;
  profileName: string;
  exportMode: AssetExportMode;
  variants: AssetManifestVariant[];
}

export interface SourceResolutionWarning {
  code: 'low_resolution' | 'non_square' | 'invalid_dimensions';
  message: string;
}

export interface SourceResolutionCheck {
  width: number;
  height: number;
  ok: boolean;
  isLowResolution: boolean;
  isNonSquare: boolean;
  warnings: SourceResolutionWarning[];
}

export function defaultIconPackOptions(): IconPackOptions {
  return {
    baseName: 'app-icon',
    paddingPercent: 14,
    maskShape: 'rounded',
    preserveTransparency: true,
    backgroundColour: '#ffffff',
    showSafeAreaGuide: true,
    targets: {
      favicon: true,
      ico: true,
      icns: true,
      ios: true,
      androidAdaptive: true,
      pwa: true,
    },
  };
}

export function defaultWebBundleOptions(): WebBundleOptions {
  return {
    baseName: 'hero-image',
    widths: [320, 640, 1280],
    densities: [1, 2],
    formats: ['webp', 'jpeg'],
    quality: 84,
    aspectRatio: 16 / 9,
    includeThumbnail: true,
    includeSocialOg: true,
    includePrintPhoto: false,
    includeHtmlSrcset: true,
    includeCssPalette: false,
  };
}

export function defaultAssetProfile(): AssetProfile {
  return {
    version: 1,
    name: 'Standard release pack',
    iconPack: defaultIconPackOptions(),
    webBundle: defaultWebBundleOptions(),
    exportMode: 'folder',
  };
}

/** Check whether a source logo meets recommended >= 1024 px and square dimensions. */
export function checkSourceResolution(width: number, height: number): SourceResolutionCheck {
  const warnings: SourceResolutionWarning[] = [];
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) {
    warnings.push({
      code: 'invalid_dimensions',
      message: 'Source dimensions must be positive numbers.',
    });
    return {
      width,
      height,
      ok: false,
      isLowResolution: true,
      isNonSquare: false,
      warnings,
    };
  }

  const isLowResolution = width < 1024 || height < 1024;
  const isNonSquare = width !== height;

  if (isLowResolution) {
    warnings.push({
      code: 'low_resolution',
      message: `Source is ${width}×${height} px. Use at least 1024×1024 px to avoid upscaling softness.`,
    });
  }
  if (isNonSquare) {
    warnings.push({
      code: 'non_square',
      message: `Source is not square (${width}×${height} px). Icons will be padded to a square canvas.`,
    });
  }

  return {
    width,
    height,
    ok: warnings.length === 0,
    isLowResolution,
    isNonSquare,
    warnings,
  };
}

function safeAssetSlug(raw: string, fallback: string): string {
  const cleaned = sanitizeFilenamePart(raw)
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return cleaned || fallback;
}

/** Compute expected filenames and pixel dimensions for all enabled icon targets. */
export function previewIconVariants(opts: IconPackOptions): AssetVariantPreview[] {
  const slug = safeAssetSlug(opts.baseName, 'icon');
  const variants: AssetVariantPreview[] = [];

  if (opts.targets.favicon) {
    for (const size of [16, 32, 48]) {
      variants.push({
        id: `favicon-${size}`,
        filename: `favicon-${size}x${size}.png`,
        target: 'favicon',
        format: 'png',
        width: size,
        height: size,
      });
    }
    variants.push({
      id: 'favicon-apple-touch-180',
      filename: 'apple-touch-icon.png',
      target: 'favicon',
      format: 'png',
      width: 180,
      height: 180,
    });
  }

  if (opts.targets.ico) {
    variants.push({
      id: 'ico-multi',
      filename: 'favicon.ico',
      target: 'ico',
      format: 'ico',
      width: 48,
      height: 48,
      note: 'Multi-size 16, 32, 48 px',
    });
  }

  if (opts.targets.icns) {
    variants.push({
      id: 'icns-multi',
      filename: `${slug}.icns`,
      target: 'icns',
      format: 'icns',
      width: 1024,
      height: 1024,
      note: 'Multi-size 16 to 1024 px',
    });
  }

  if (opts.targets.ios) {
    for (const size of [120, 152, 167, 180, 1024]) {
      variants.push({
        id: `ios-${size}`,
        filename: `ios/AppIcon-${size}x${size}.png`,
        target: 'ios',
        format: 'png',
        width: size,
        height: size,
        note: 'Opaque background',
      });
    }
  }

  if (opts.targets.androidAdaptive) {
    const densities: ReadonlyArray<{ bucket: string; px: number }> = [
      { bucket: 'mdpi', px: 108 },
      { bucket: 'hdpi', px: 162 },
      { bucket: 'xhdpi', px: 216 },
      { bucket: 'xxhdpi', px: 324 },
      { bucket: 'xxxhdpi', px: 432 },
    ];
    for (const entry of densities) {
      variants.push({
        id: `android-fg-${entry.bucket}`,
        filename: `android/mipmap-${entry.bucket}/ic_launcher_foreground.png`,
        target: 'android-adaptive',
        format: 'png',
        width: entry.px,
        height: entry.px,
        note: 'Foreground layer (66% safe zone)',
      });
      variants.push({
        id: `android-bg-${entry.bucket}`,
        filename: `android/mipmap-${entry.bucket}/ic_launcher_background.png`,
        target: 'android-adaptive',
        format: 'png',
        width: entry.px,
        height: entry.px,
        note: 'Background layer',
      });
    }
  }

  if (opts.targets.pwa) {
    variants.push(
      {
        id: 'pwa-192',
        filename: 'pwa/icon-192x192.png',
        target: 'pwa',
        format: 'png',
        width: 192,
        height: 192,
      },
      {
        id: 'pwa-512',
        filename: 'pwa/icon-512x512.png',
        target: 'pwa',
        format: 'png',
        width: 512,
        height: 512,
      },
      {
        id: 'pwa-512-maskable',
        filename: 'pwa/icon-512x512-maskable.png',
        target: 'pwa',
        format: 'png',
        width: 512,
        height: 512,
        note: 'Maskable safe zone',
      },
      {
        id: 'pwa-manifest',
        filename: 'pwa/site.webmanifest',
        target: 'pwa',
        format: 'json',
        width: 0,
        height: 0,
        note: 'Web app manifest (no branding)',
      },
    );
  }

  return variants;
}

function formatExtension(format: WebImageFormat): string {
  return format === 'jpeg' ? 'jpg' : format;
}

/** Compute expected filenames and dimensions for responsive web, social, print, and code snippets. */
export function previewWebVariants(opts: WebBundleOptions): AssetVariantPreview[] {
  const slug = safeAssetSlug(opts.baseName, 'asset');
  const ratio = opts.aspectRatio && opts.aspectRatio > 0 ? opts.aspectRatio : 16 / 9;
  const widths = Array.from(
    new Set(opts.widths.map((w) => Math.round(w)).filter((w) => Number.isFinite(w) && w >= 16 && w <= 16384)),
  ).sort((a, b) => a - b);
  const densities = Array.from(new Set(opts.densities)).sort((a, b) => a - b);
  const formats = Array.from(new Set(opts.formats));
  const variants: AssetVariantPreview[] = [];

  for (const width of widths) {
    for (const scale of densities) {
      const pxWidth = width * scale;
      const pxHeight = Math.max(1, Math.round(pxWidth / ratio));
      for (const format of formats) {
        const ext = formatExtension(format);
        variants.push({
          id: `web-${width}w-${scale}x-${format}`,
          filename: `web/${slug}-${width}w-${scale}x.${ext}`,
          target: 'web-responsive',
          format,
          width: pxWidth,
          height: pxHeight,
          scale,
          note: `${width}w @${scale}x`,
        });
      }
    }
  }

  const primaryFormat: WebImageFormat = formats[0] ?? 'webp';
  const primaryExt = formatExtension(primaryFormat);

  if (opts.includeThumbnail) {
    variants.push({
      id: 'web-thumbnail',
      filename: `web/${slug}-thumb-320x240.${primaryExt}`,
      target: 'thumbnail',
      format: primaryFormat,
      width: 320,
      height: 240,
      note: 'Thumbnail',
    });
  }

  if (opts.includeSocialOg) {
    variants.push({
      id: 'web-social-og',
      filename: `social/${slug}-og-1200x630.jpg`,
      target: 'social-og',
      format: 'jpeg',
      width: 1200,
      height: 630,
      note: 'Open Graph 1.91:1',
    });
  }

  if (opts.includePrintPhoto) {
    variants.push({
      id: 'print-photo-4x6',
      filename: `print/${slug}-print-1800x1200.jpg`,
      target: 'print-photo',
      format: 'jpeg',
      width: 1800,
      height: 1200,
      note: '300 DPI (6×4 in)',
    });
  }

  if (opts.includeHtmlSrcset) {
    variants.push({
      id: 'snippet-html-srcset',
      filename: `snippets/${slug}-picture.html`,
      target: 'snippet',
      format: 'html',
      width: 0,
      height: 0,
      note: 'Responsive <picture> markup',
    });
  }

  if (opts.includeCssPalette) {
    variants.push({
      id: 'snippet-css-palette',
      filename: `snippets/${slug}-palette.css`,
      target: 'snippet',
      format: 'css',
      width: 0,
      height: 0,
      note: 'CSS custom property palette',
    });
  }

  return variants;
}

/** Return only the failed variants from an asset export manifest for failure-only retry. */
export function failedAssetVariants(manifest: AssetManifest): AssetManifestVariant[] {
  return manifest.variants.filter((variant) => variant.status === 'failed');
}

/** Build clean HTML <picture> srcset markup with zero branding. */
export function buildHtmlSrcsetSnippet(opts: WebBundleOptions): string {
  const slug = safeAssetSlug(opts.baseName, 'asset');
  const widths = Array.from(new Set(opts.widths.filter((w) => w >= 16))).sort((a, b) => a - b);
  const formats = Array.from(new Set(opts.formats));
  const fallbackFormat: WebImageFormat = formats.includes('jpeg')
    ? 'jpeg'
    : formats.includes('png')
      ? 'png'
      : (formats[0] ?? 'webp');
  const fallbackExt = formatExtension(fallbackFormat);
  const largest = widths[widths.length - 1] ?? 1280;

  const sources = formats
    .filter((f) => f !== fallbackFormat)
    .map((format) => {
      const ext = formatExtension(format);
      const list = widths.map((w) => `web/${slug}-${w}w-1x.${ext} ${w}w`).join(', ');
      return `  <source type="image/${format}" srcset="${list}" sizes="100vw" />`;
    });

  const fallbackList = widths.map((w) => `web/${slug}-${w}w-1x.${fallbackExt} ${w}w`).join(', ');
  return [
    '<picture>',
    ...sources,
    `  <img src="web/${slug}-${largest}w-1x.${fallbackExt}" srcset="${fallbackList}" sizes="100vw" alt="" loading="lazy" decoding="async" />`,
    '</picture>',
  ].join('\n');
}

/** Build clean CSS palette custom properties with zero branding. */
export function buildCssPaletteSnippet(colours: ReadonlyArray<string>): string {
  const palette = colours.length > 0 ? colours : ['#1b263b', '#0d5c36', '#f4f6f5', '#f09a00'];
  const lines = palette.map((hex, index) => `  --asset-colour-${index + 1}: ${hex};`);
  return [':root {', ...lines, '}'].join('\n');
}

/** Build a clean export manifest containing zero author or application branding. */
export function buildCleanManifest(profile: AssetProfile, variants: AssetManifestVariant[]): AssetManifest {
  return {
    version: 1,
    profileName: profile.name.trim() || 'Asset pack',
    exportMode: profile.exportMode,
    variants: variants.map((v) => ({
      id: v.id,
      filename: v.filename,
      target: v.target,
      format: v.format,
      width: v.width,
      height: v.height,
      status: v.status,
      ...(v.bytes !== undefined ? { bytes: v.bytes } : {}),
      ...(v.error !== undefined ? { error: v.error } : {}),
    })),
  };
}

/** Serialize an asset profile to clean JSON without author or application branding. */
export function serializeAssetProfile(profile: AssetProfile): string {
  const clean: AssetProfile = {
    version: 1,
    name: profile.name.trim() || 'Asset pack',
    iconPack: {
      baseName: safeAssetSlug(profile.iconPack.baseName, 'icon'),
      paddingPercent: Math.min(40, Math.max(0, Math.round(profile.iconPack.paddingPercent))),
      maskShape: profile.iconPack.maskShape,
      preserveTransparency: Boolean(profile.iconPack.preserveTransparency),
      backgroundColour: profile.iconPack.backgroundColour,
      showSafeAreaGuide: Boolean(profile.iconPack.showSafeAreaGuide),
      targets: { ...profile.iconPack.targets },
    },
    webBundle: {
      baseName: safeAssetSlug(profile.webBundle.baseName, 'asset'),
      widths: Array.from(new Set(profile.webBundle.widths.filter((w) => Number.isFinite(w) && w >= 16))).sort((a, b) => a - b),
      densities: Array.from(new Set(profile.webBundle.densities)).sort((a, b) => a - b),
      formats: Array.from(new Set(profile.webBundle.formats)),
      quality: Math.min(100, Math.max(1, Math.round(profile.webBundle.quality))),
      aspectRatio: profile.webBundle.aspectRatio ?? 16 / 9,
      includeThumbnail: Boolean(profile.webBundle.includeThumbnail),
      includeSocialOg: Boolean(profile.webBundle.includeSocialOg),
      includePrintPhoto: Boolean(profile.webBundle.includePrintPhoto),
      includeHtmlSrcset: Boolean(profile.webBundle.includeHtmlSrcset),
      includeCssPalette: Boolean(profile.webBundle.includeCssPalette),
    },
    exportMode: profile.exportMode === 'zip' ? 'zip' : 'folder',
  };
  return JSON.stringify(clean, null, 2);
}

/** Parse and validate a saved asset profile JSON string. */
export function parseAssetProfile(json: string): { ok: true; profile: AssetProfile } | { ok: false; error: string } {
  try {
    const raw: unknown = JSON.parse(json);
    if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
      return { ok: false, error: 'Profile JSON must be an object.' };
    }
    const obj = raw as Record<string, unknown>;
    if (obj.version !== 1) {
      return { ok: false, error: 'Unsupported profile version. Expected version 1.' };
    }
    if (typeof obj.name !== 'string' || !obj.name.trim()) {
      return { ok: false, error: 'Profile must include a non-empty name.' };
    }
    const base = defaultAssetProfile();
    const rawIcon = typeof obj.iconPack === 'object' && obj.iconPack !== null ? (obj.iconPack as Record<string, unknown>) : {};
    const rawTargets =
      typeof rawIcon.targets === 'object' && rawIcon.targets !== null ? (rawIcon.targets as Record<string, unknown>) : {};
    const rawWeb = typeof obj.webBundle === 'object' && obj.webBundle !== null ? (obj.webBundle as Record<string, unknown>) : {};

    const validMask = (v: unknown): IconMaskShape =>
      v === 'none' || v === 'circle' || v === 'rounded' || v === 'squircle' ? v : base.iconPack.maskShape;
    const validFormats = Array.isArray(rawWeb.formats)
      ? rawWeb.formats.filter((f): f is WebImageFormat => f === 'webp' || f === 'avif' || f === 'jpeg' || f === 'png')
      : base.webBundle.formats;
    const validDensities = Array.isArray(rawWeb.densities)
      ? rawWeb.densities.filter((d): d is PixelDensity => d === 1 || d === 2 || d === 3)
      : base.webBundle.densities;
    const validWidths = Array.isArray(rawWeb.widths)
      ? rawWeb.widths.filter((w): w is number => typeof w === 'number' && Number.isFinite(w) && w >= 16 && w <= 16384)
      : base.webBundle.widths;

    const profile: AssetProfile = {
      version: 1,
      name: obj.name.trim(),
      iconPack: {
        baseName: typeof rawIcon.baseName === 'string' ? safeAssetSlug(rawIcon.baseName, 'icon') : base.iconPack.baseName,
        paddingPercent:
          typeof rawIcon.paddingPercent === 'number'
            ? Math.min(40, Math.max(0, Math.round(rawIcon.paddingPercent)))
            : base.iconPack.paddingPercent,
        maskShape: validMask(rawIcon.maskShape),
        preserveTransparency:
          typeof rawIcon.preserveTransparency === 'boolean' ? rawIcon.preserveTransparency : base.iconPack.preserveTransparency,
        backgroundColour:
          typeof rawIcon.backgroundColour === 'string' && /^#[0-9a-fA-F]{6}$/.test(rawIcon.backgroundColour)
            ? rawIcon.backgroundColour
            : base.iconPack.backgroundColour,
        showSafeAreaGuide:
          typeof rawIcon.showSafeAreaGuide === 'boolean' ? rawIcon.showSafeAreaGuide : base.iconPack.showSafeAreaGuide,
        targets: {
          favicon: typeof rawTargets.favicon === 'boolean' ? rawTargets.favicon : base.iconPack.targets.favicon,
          ico: typeof rawTargets.ico === 'boolean' ? rawTargets.ico : base.iconPack.targets.ico,
          icns: typeof rawTargets.icns === 'boolean' ? rawTargets.icns : base.iconPack.targets.icns,
          ios: typeof rawTargets.ios === 'boolean' ? rawTargets.ios : base.iconPack.targets.ios,
          androidAdaptive:
            typeof rawTargets.androidAdaptive === 'boolean' ? rawTargets.androidAdaptive : base.iconPack.targets.androidAdaptive,
          pwa: typeof rawTargets.pwa === 'boolean' ? rawTargets.pwa : base.iconPack.targets.pwa,
        },
      },
      webBundle: {
        baseName: typeof rawWeb.baseName === 'string' ? safeAssetSlug(rawWeb.baseName, 'asset') : base.webBundle.baseName,
        widths: validWidths.length > 0 ? validWidths : base.webBundle.widths,
        densities: validDensities.length > 0 ? validDensities : base.webBundle.densities,
        formats: validFormats.length > 0 ? validFormats : base.webBundle.formats,
        quality:
          typeof rawWeb.quality === 'number' ? Math.min(100, Math.max(1, Math.round(rawWeb.quality))) : base.webBundle.quality,
        aspectRatio:
          typeof rawWeb.aspectRatio === 'number' && rawWeb.aspectRatio > 0 ? rawWeb.aspectRatio : base.webBundle.aspectRatio,
        includeThumbnail:
          typeof rawWeb.includeThumbnail === 'boolean' ? rawWeb.includeThumbnail : base.webBundle.includeThumbnail,
        includeSocialOg: typeof rawWeb.includeSocialOg === 'boolean' ? rawWeb.includeSocialOg : base.webBundle.includeSocialOg,
        includePrintPhoto:
          typeof rawWeb.includePrintPhoto === 'boolean' ? rawWeb.includePrintPhoto : base.webBundle.includePrintPhoto,
        includeHtmlSrcset:
          typeof rawWeb.includeHtmlSrcset === 'boolean' ? rawWeb.includeHtmlSrcset : base.webBundle.includeHtmlSrcset,
        includeCssPalette:
          typeof rawWeb.includeCssPalette === 'boolean' ? rawWeb.includeCssPalette : base.webBundle.includeCssPalette,
      },
      exportMode: obj.exportMode === 'zip' ? 'zip' : 'folder',
    };

    return { ok: true, profile };
  } catch {
    return { ok: false, error: 'Invalid JSON syntax.' };
  }
}
