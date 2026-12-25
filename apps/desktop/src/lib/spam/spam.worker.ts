import { checker, type Checker, type RuleSet } from './engine';
import rules from './rules.json';

let check: Checker | null = null;
self.onmessage = (e: MessageEvent<{ id: number; source: string; sender: string }>) => {
  const { id, source, sender } = e.data;
  try {
    check ??= checker(rules as unknown as RuleSet);
    const { score, hits, checked, skipped } = check(source, sender);
    self.postMessage({ id, report: { score, hits, checked, skipped } });
  } catch {
    self.postMessage({ id, report: null });
  }
};
