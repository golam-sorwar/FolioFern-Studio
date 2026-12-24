/** What a search box finds: tools by name or need, and plain requests typed as words. */
import { understand, type Command } from './commands';
import { findTools, type Tool } from './tools';

export type SearchRow = { key: string; tool: Tool } | { key: string; command: Command; option: number };
export interface SearchResult {
  rows: SearchRow[];
  /** A part that looks like an instruction but isn’t understood. */
  missed: string;
}

/** A tool whose name is being typed comes first, then what the words ask for. */
export function findAnything(query: string, installed: string[] = [], usual: string[] = installed): SearchResult {
  const typed = query.trim().toLowerCase();
  const list: SearchRow[] = findTools(query).map((tool) => ({ key: tool.id, tool }));
  const reading = understand(query, installed, usual);
  const asked: SearchRow[] = reading.commands.map((command, option) => ({ key: `ask-${option}`, command, option }));
  const first = list[0];
  const named = !!typed && !!first && 'tool' in first && first.tool.name.toLowerCase().startsWith(typed);
  // Words that name a tool are a search that succeeded, not an instruction that failed.
  return { rows: named ? [...list, ...asked] : [...asked, ...list], missed: list.length ? '' : reading.missed };
}
