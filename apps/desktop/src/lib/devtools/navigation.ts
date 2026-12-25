/** Navigation mapping between the 8 sidebar shortcuts and the 4 redesigned workspaces (JSON Studio and Email Sandbox stay independent). */
import type { DevToolId } from '@/lib/devtools';
import type { IconName } from '@/lib/icons';

export type WorkspaceGroup = 'json' | 'text-utilities' | 'diagnostics' | 'design' | 'email' | 'codes';

export type TextUtilitiesMode = 'transform' | 'lines' | 'regex' | 'uuid' | 'timestamp' | 'cron';
export type DiagnosticsMode = 'logs' | 'env-compare' | 'har' | 'jwt';
export type MergedMode = TextUtilitiesMode | DiagnosticsMode;

export interface ModeTabSpec<M extends string = string> {
  id: M;
  label: string;
  icon: IconName;
  owner: DevToolId;
  description: string;
}

/** Shared mode row for sidebar rows 2 (Text & Encoding) and 3 (Dev Utilities). */
export const TEXT_UTILITIES_MODES: readonly ModeTabSpec<TextUtilitiesMode>[] = [
  { id: 'transform', label: 'Transform', icon: 'convert', owner: 'text', description: 'Base64, URL, HTML and Unicode' },
  { id: 'lines', label: 'Lines', icon: 'align-left', owner: 'text', description: 'Sort and deduplicate lines' },
  { id: 'regex', label: 'Regex', icon: 'search', owner: 'utilities', description: 'Bounded regular expression tester' },
  { id: 'uuid', label: 'UUID', icon: 'hash', owner: 'utilities', description: 'Generate UUID v4 or v7 identifiers' },
  {
    id: 'timestamp',
    label: 'Unix Time',
    icon: 'history',
    owner: 'utilities',
    description: 'Convert Unix seconds and milliseconds',
  },
  { id: 'cron', label: 'Cron', icon: 'checklist', owner: 'utilities', description: 'Validate 5-field cron schedules' },
];

/** Shared mode row for sidebar rows 4 (Logs & .env Compare) and 5 (HAR & JWT Inspector). */
export const DIAGNOSTICS_MODES: readonly ModeTabSpec<DiagnosticsMode>[] = [
  { id: 'logs', label: 'Log Filter', icon: 'doc', owner: 'logs-env', description: 'Filter log lines with masking' },
  { id: 'env-compare', label: '.env Compare', icon: 'compare', owner: 'logs-env', description: 'Compare .env files safely' },
  { id: 'har', label: 'HAR Inspector', icon: 'shield', owner: 'http-jwt', description: 'Inspect masked local HAR captures' },
  { id: 'jwt', label: 'JWT Decoder', icon: 'lock', owner: 'http-jwt', description: 'Decode JWT claims without verification' },
];

export function workspaceGroupForTool(id: DevToolId): WorkspaceGroup {
  switch (id) {
    case 'structured':
    case 'codegen':
      return 'json';
    case 'text':
    case 'utilities':
      return 'text-utilities';
    case 'logs-env':
    case 'http-jwt':
      return 'diagnostics';
    case 'design':
      return 'design';
    case 'email':
      return 'email';
    case 'codes':
      return 'codes';
  }
}

export function ownerToolForTextUtilitiesMode(mode: TextUtilitiesMode): 'text' | 'utilities' {
  return mode === 'transform' || mode === 'lines' ? 'text' : 'utilities';
}

export function ownerToolForDiagnosticsMode(mode: DiagnosticsMode): 'logs-env' | 'http-jwt' {
  return mode === 'logs' || mode === 'env-compare' ? 'logs-env' : 'http-jwt';
}

export function defaultTextUtilitiesModeForTool(tool: 'text' | 'utilities'): TextUtilitiesMode {
  return tool === 'text' ? 'transform' : 'regex';
}

export function defaultDiagnosticsModeForTool(tool: 'logs-env' | 'http-jwt'): DiagnosticsMode {
  return tool === 'logs-env' ? 'env-compare' : 'jwt';
}

export function compatibleTextUtilitiesMode(
  tool: 'text' | 'utilities',
  remembered: TextUtilitiesMode | undefined,
): TextUtilitiesMode {
  if (remembered && ownerToolForTextUtilitiesMode(remembered) === tool) return remembered;
  return defaultTextUtilitiesModeForTool(tool);
}

export function compatibleDiagnosticsMode(
  tool: 'logs-env' | 'http-jwt',
  remembered: DiagnosticsMode | undefined,
): DiagnosticsMode {
  if (remembered && ownerToolForDiagnosticsMode(remembered) === tool) return remembered;
  return defaultDiagnosticsModeForTool(tool);
}

export type ResolvedSearchTarget =
  | { kind: 'text-utilities'; mode: TextUtilitiesMode; transform?: 'base64' | 'url' | 'html' | 'unicode' }
  | { kind: 'diagnostics'; mode: DiagnosticsMode }
  | { kind: 'json'; studioMode: 'codegen' | 'compare' | 'structured' };

const SEARCH_RULES: readonly { pattern: RegExp; target: ResolvedSearchTarget; tool: DevToolId }[] = [
  { pattern: /\bbase64\b/i, tool: 'text', target: { kind: 'text-utilities', mode: 'transform', transform: 'base64' } },
  { pattern: /\burl\b/i, tool: 'text', target: { kind: 'text-utilities', mode: 'transform', transform: 'url' } },
  {
    pattern: /\bhtml\s*entit|\bentit(?:y|ies)\b/i,
    tool: 'text',
    target: { kind: 'text-utilities', mode: 'transform', transform: 'html' },
  },
  {
    pattern: /\bunicode\b|\butf-?8\b/i,
    tool: 'text',
    target: { kind: 'text-utilities', mode: 'transform', transform: 'unicode' },
  },
  { pattern: /\bsort\b|\bdedup|\blines?\b/i, tool: 'text', target: { kind: 'text-utilities', mode: 'lines' } },
  { pattern: /\bregex\b|\bregexp\b/i, tool: 'utilities', target: { kind: 'text-utilities', mode: 'regex' } },
  { pattern: /\buuid\b/i, tool: 'utilities', target: { kind: 'text-utilities', mode: 'uuid' } },
  { pattern: /\bunix\b|\btimestamp\b/i, tool: 'utilities', target: { kind: 'text-utilities', mode: 'timestamp' } },
  { pattern: /\bcron\b/i, tool: 'utilities', target: { kind: 'text-utilities', mode: 'cron' } },
  { pattern: /\blogs?\b/i, tool: 'logs-env', target: { kind: 'diagnostics', mode: 'logs' } },
  { pattern: /\b\.?env\b|\bdotenv\b/i, tool: 'logs-env', target: { kind: 'diagnostics', mode: 'env-compare' } },
  { pattern: /\bhar\b/i, tool: 'http-jwt', target: { kind: 'diagnostics', mode: 'har' } },
  { pattern: /\bjwt\b|\bclaims?\b|\btoken\b/i, tool: 'http-jwt', target: { kind: 'diagnostics', mode: 'jwt' } },
  { pattern: /code from json|typescript|codegen/i, tool: 'structured', target: { kind: 'json', studioMode: 'codegen' } },
  { pattern: /\bdiff\b|\bcompare\b/i, tool: 'structured', target: { kind: 'json', studioMode: 'compare' } },
];

/** Resolves an exact task search phrase only when a sidebar shortcut is activated. Typing alone never mutates drafts. */
export function resolveTaskSearch(tool: DevToolId, query: string): ResolvedSearchTarget | null {
  const q = query.trim();
  if (!q) return null;
  const effectiveTool: DevToolId = tool === 'codegen' ? 'structured' : tool;
  for (const rule of SEARCH_RULES) {
    if (rule.tool === effectiveTool && rule.pattern.test(q)) {
      return rule.target;
    }
  }
  return null;
}
