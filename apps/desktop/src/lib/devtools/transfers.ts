/** Session-only in-memory transfer contract strictly between the 4 redesigned workspaces (never JSON Studio or Email Sandbox). */
import { ref } from 'vue';
import type { DevToolId } from '@/lib/devtools';

export type TransferKind = 'text' | 'lines' | 'timestamp' | 'code-payload' | 'color-pair' | 'batch-rows';

export interface TransferPayload {
  id: string;
  sourceTool: Exclude<DevToolId, 'structured' | 'codegen' | 'email'>;
  sourceLabel: string;
  destinationTool: Exclude<DevToolId, 'structured' | 'codegen' | 'email'>;
  destinationMode: string;
  kind: TransferKind;
  summary: string;
  content: string;
  sensitive: boolean;
  createdAt: number;
}

const MAX_TRANSFER_CHARS = 128_000;
const ALLOWED_TOOLS = new Set<DevToolId>(['text', 'utilities', 'logs-env', 'http-jwt', 'design', 'codes']);

export const pendingTransfer = ref<TransferPayload | null>(null);

let transferSeq = 1;

/** Prepares a bounded in-memory transfer. Never touches clipboard, URLs, history, or localStorage. */
export function prepareTransfer(input: {
  sourceTool: DevToolId;
  sourceLabel: string;
  destinationTool: DevToolId;
  destinationMode: string;
  kind: TransferKind;
  summary: string;
  content: string;
  sensitive?: boolean;
}): { ok: true; payload: TransferPayload } | { ok: false; error: string } {
  if (!ALLOWED_TOOLS.has(input.sourceTool) || !ALLOWED_TOOLS.has(input.destinationTool)) {
    return { ok: false, error: 'Transfers are available only between the redesigned developer workspaces.' };
  }
  if (!input.content) {
    return { ok: false, error: 'Select content before opening it in another tool.' };
  }
  if (input.content.length > MAX_TRANSFER_CHARS) {
    return {
      ok: false,
      error: `Selection exceeds the ${MAX_TRANSFER_CHARS.toLocaleString('en-US')}-character transfer limit. Select a smaller excerpt.`,
    };
  }
  const payload: TransferPayload = {
    id: `xfer-${transferSeq++}`,
    sourceTool: input.sourceTool as TransferPayload['sourceTool'],
    sourceLabel: input.sourceLabel,
    destinationTool: input.destinationTool as TransferPayload['destinationTool'],
    destinationMode: input.destinationMode,
    kind: input.kind,
    summary: input.summary,
    content: input.content,
    sensitive: Boolean(input.sensitive),
    createdAt: Date.now(),
  };
  return { ok: true, payload };
}

export function clearPendingTransfer() {
  pendingTransfer.value = null;
}

export function acceptPendingTransfer(id: string): TransferPayload | null {
  const cur = pendingTransfer.value;
  if (!cur || cur.id !== id) return null;
  pendingTransfer.value = null;
  return cur;
}
