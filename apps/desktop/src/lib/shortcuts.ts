/** Keyboard shortcuts. Command on macOS, Control elsewhere; never taken while typing. */
import { computed, inject, onMounted, onUnmounted, type ComputedRef, type InjectionKey } from 'vue';
import { settings } from './store';

export const mac = /Mac|iPhone|iPad/.test(navigator.platform);
export const commands = {
  open: ['Open files', 'Mod+O'],
  save: ['Save', 'Mod+S'],
  'save-as': ['Save a copy', 'Mod+Shift+S'],
  print: ['Print', 'Mod+P'],
  find: ['Find', 'Mod+F'],
  undo: ['Undo', 'Mod+Z'],
  redo: ['Redo', mac ? 'Mod+Shift+Z' : 'Mod+Y'],
  palette: ['Find a tool', 'Mod+K'],
  close: ['Close tab', 'Mod+W'],
  'zoom-in': ['Zoom in', 'Mod+='],
  'zoom-out': ['Zoom out', 'Mod+-'],
  'zoom-fit': ['Fit to window', 'Mod+0'],
  present: ['Full screen', 'F5'],
  delete: ['Delete selection', 'Delete'],
  jobs: ['What’s running', 'Mod+J'],
  settings: ['Settings', 'Mod+,'],
  'md-view': ['Markdown: next view', 'Alt+Shift+V'],
  'md-side': ['Markdown: outline', 'Mod+Shift+L'],
  'md-switch': ['Markdown: go to a document', 'Mod+Shift+O'],
  'md-replace': ['Markdown: replace', 'Mod+H'],
  'md-strong': ['Markdown: bold', 'Mod+B'],
  'md-emphasis': ['Markdown: italic', 'Mod+I'],
  'md-code': ['Markdown: code', 'Mod+E'],
  'md-strike': ['Markdown: strike through', 'Mod+Shift+X'],
  'md-highlight': ['Markdown: highlight', 'Mod+Shift+H'],
  'md-link': ['Markdown: link', 'Mod+Shift+K'],
  'md-bullets': ['Markdown: list', 'Alt+Shift+U'],
  'md-numbers': ['Markdown: numbered list', 'Alt+Shift+O'],
  'md-tasks': ['Markdown: tasks', 'Alt+Shift+T'],
  'md-tick': ['Markdown: tick a task', 'Mod+Enter'],
  'md-quote': ['Markdown: quote', 'Alt+Shift+Q'],
  'md-up': ['Markdown: move up', 'Alt+ArrowUp'],
  'md-down': ['Markdown: move down', 'Alt+ArrowDown'],
  'md-copy': ['Markdown: copy line', 'Alt+Shift+ArrowDown'],
  'md-drop': ['Markdown: delete line', 'Mod+Shift+Backspace'],
  'md-next': ['Markdown: also select the next match', 'Mod+D'],
  'md-above': ['Markdown: cursor above', 'Mod+Alt+ArrowUp'],
  'md-below': ['Markdown: cursor below', 'Mod+Alt+ArrowDown'],
  'md-fold': ['Markdown: fold', 'Mod+Shift+M'],
  'md-back': ['Markdown: back', 'Alt+ArrowLeft'],
  'md-forward': ['Markdown: forward', 'Alt+ArrowRight'],
  'md-quiet': ['Markdown: only the text', 'F11'],
  'capture-shot': ['Capture: take screenshot', 'Mod+Alt+S'],
  'capture-area': ['Capture: capture area', 'Mod+Alt+A'],
  'capture-record': ['Capture: start or stop recording', 'Mod+Alt+R'],
  'capture-pause': ['Capture: pause or resume recording', 'Mod+Alt+P'],
  'capture-mute': ['Capture: mute or unmute microphone', 'Mod+Alt+M'],
} as const;
export type CommandName = keyof typeof commands;
const aliases: Partial<Record<CommandName, string[]>> = {
  redo: ['Mod+Shift+Z'],
  'zoom-in': ['Mod++', 'Mod+Shift++'],
  delete: ['Backspace'],
};
export const combo = (c: CommandName): string => settings.shortcuts[c] ?? commands[c][1];
export function pressed(e: KeyboardEvent): string {
  // On a Mac, Option types another character, such as ◊ for V, so the letter comes from the key itself.
  const letter = e.altKey && !/^[a-z]$/i.test(e.key) ? /^Key([A-Z])$/.exec(e.code)?.[1] : undefined;
  const k = letter ?? (e.key === ' ' ? 'Space' : e.key.length === 1 ? e.key.toUpperCase() : e.key);
  return [(mac ? e.metaKey : e.ctrlKey) && 'Mod', e.altKey && 'Alt', e.shiftKey && 'Shift', k].filter(Boolean).join('+');
}
export const label = (s: string): string =>
  mac ? s.replace('Mod+', '⌘').replace('Shift+', '⇧').replace('Alt+', '⌥') : s.replace('Mod', 'Ctrl');
export const hint = (c: CommandName): string => `${commands[c][0]} (${label(combo(c))})`;
export const typing = (t: EventTarget | null): boolean =>
  t instanceof HTMLElement &&
  (t.isContentEditable ||
    t instanceof HTMLTextAreaElement ||
    t instanceof HTMLSelectElement ||
    (t instanceof HTMLInputElement && !['checkbox', 'radio', 'range', 'color', 'button'].includes(t.type)));

/** Whether the surrounding tab is the visible one. */
export const tabVisible: InjectionKey<ComputedRef<boolean>> = Symbol('tab');
export const useVisible = (): ComputedRef<boolean> =>
  inject(
    tabVisible,
    computed(() => true),
  );

/** Later registrations win, so an open document handles Save before the window does. */
type Handlers = Partial<Record<CommandName, () => void>>;
const stack: { on: ComputedRef<boolean>; h: Handlers }[] = [];
/** Open dialogs; nothing behind one may react to a key. */
export const modals = { open: 0 };
function onKey(e: KeyboardEvent): void {
  const p = pressed(e),
    text = typing(e.target);
  // A reload would throw away everything unsaved, whatever else has the key.
  const refresh = /^(Mod\+(Shift\+)?R|(Mod\+)?(Shift\+)?F5|BrowserRefresh)$/.test(p);
  const taken = e.defaultPrevented;
  if (refresh) e.preventDefault();
  if (taken || modals.open) return;
  const matched = (Object.keys(commands) as CommandName[]).filter((name) => {
    const base = combo(name);
    return p === base || (settings.shortcuts[name] === undefined && aliases[name]?.includes(p));
  });
  if (!matched.length) return;
  for (let i = stack.length - 1; i >= 0; i--) {
    const entry = stack[i];
    if (!entry?.on.value) continue;
    for (const name of matched) {
      // Text boxes keep their own undo, deletion and plain keys. Commands for writing are for text boxes.
      if (text && !name.startsWith('md-') && (!p.startsWith('Mod+') || name === 'undo' || name === 'redo')) continue;
      const h = entry.h[name];
      if (h) {
        e.preventDefault();
        h();
        return;
      }
    }
  }
}
export function useShortcuts(h: Handlers): void {
  const entry = { on: useVisible(), h };
  onMounted(() => {
    if (!stack.length) window.addEventListener('keydown', onKey);
    stack.push(entry);
  });
  onUnmounted(() => {
    const i = stack.indexOf(entry);
    if (i >= 0) stack.splice(i, 1);
    if (!stack.length) window.removeEventListener('keydown', onKey);
  });
}
