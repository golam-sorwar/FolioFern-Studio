import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { BASE64_MAX_INPUT_BYTES, runBase64 } from '@/lib/devtools/base64';
import {
  DIAGNOSTICS_MODES,
  TEXT_UTILITIES_MODES,
  compatibleDiagnosticsMode,
  compatibleTextUtilitiesMode,
  resolveTaskSearch,
  workspaceGroupForTool,
} from '@/lib/devtools/navigation';
import { DEV_TOOLS, searchDevTools } from '@/lib/devtools';
import { findTools } from '@/lib/tools';
import { unsaved } from '@/lib/store';
import DevToolsView from '@/views/DevToolsView.vue';

const mockBridge = vi.hoisted(() => ({ calls: [] as [string, any][], copied: [] as string[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: any) => {
    mockBridge.calls.push([name, args]);
    if (name === 'pickSave') return Promise.resolve({ grant: 'save-grant' });
    if (name === 'pickFiles') return Promise.resolve([{ handle: 'file-h1', name: 'sample.txt', bytes: 11, revision: '1' }]);
    if (name === 'runTool' && args?.kind === 'devtools.open') return Promise.resolve({ text: 'Hello café!' });
    if (name === 'runTool' && args?.kind === 'devtools.save') return Promise.resolve({ bytes: args.params.content.length });
    return Promise.resolve(null);
  },
}));
vi.mock('@/lib/clipboard', () => ({
  copyText: (text: string) => {
    mockBridge.copied.push(text);
    return Promise.resolve(true);
  },
}));

afterEach(() => {
  mockBridge.calls.length = 0;
  mockBridge.copied.length = 0;
});

describe('Base64 pure helper', () => {
  it('round-trips ASCII, Unicode and emoji in standard and URL-safe modes', () => {
    const samples = ['Hello', 'QuireHut — offline tools & café 100% local', 'subjects?_d=1+2/3', 'বাংলা 🚀', ''];
    for (const sample of samples) {
      for (const alphabet of ['standard', 'url-safe'] as const) {
        const enc = runBase64(sample, { direction: 'encode', alphabet, padding: true, lineWrap: 0, strict: true });
        expect(enc.ok).toBe(true);
        if (alphabet === 'url-safe') {
          expect(enc.output).not.toMatch(/[+/]/);
        }
        const dec = runBase64(enc.output, { direction: 'decode', alphabet, padding: true, lineWrap: 0, strict: true });
        expect(dec.ok).toBe(true);
        expect(dec.output).toBe(sample);
      }
    }
  });

  it('supports omitting padding and wrapping lines at 64 or 76 characters', () => {
    const unpadded = runBase64('f', { direction: 'encode', alphabet: 'standard', padding: false, lineWrap: 0, strict: true });
    expect(unpadded.ok).toBe(true);
    expect(unpadded.output).toBe('Zg');
    expect(unpadded.warnings[0]).toMatch(/Padding/i);

    const strictMissingPad = runBase64('Zg', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(strictMissingPad.ok).toBe(false);
    expect(strictMissingPad.error).toMatch(/Missing padding/i);

    const acceptedUnpadded = runBase64('Zg', {
      direction: 'decode',
      alphabet: 'standard',
      padding: false,
      lineWrap: 0,
      strict: true,
    });
    expect(acceptedUnpadded.ok).toBe(true);
    expect(acceptedUnpadded.output).toBe('f');

    const longInput = 'A'.repeat(120);
    const wrapped64 = runBase64(longInput, {
      direction: 'encode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 64,
      strict: true,
    });
    expect(wrapped64.ok).toBe(true);
    expect(wrapped64.output.split('\n')[0]).toHaveLength(64);
    expect(
      runBase64(wrapped64.output, { direction: 'decode', alphabet: 'standard', padding: true, lineWrap: 0, strict: true }).output,
    ).toBe(longInput);
  });

  it('reports precise diagnostics for invalid characters, wrong alphabet, whitespace, padding and trailing bits', () => {
    const wrongAlpha = runBase64('ab-c', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(wrongAlpha.ok).toBe(false);
    expect(wrongAlpha.errorOffset).toBe(2);
    expect(wrongAlpha.errorLine).toBe(1);
    expect(wrongAlpha.errorColumn).toBe(3);
    expect(wrongAlpha.error).toMatch(/URL-safe/);

    const innerSpace = runBase64('SGVs bG8=', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(innerSpace.ok).toBe(false);
    expect(innerSpace.errorOffset).toBe(4);

    const lenientSpace = runBase64('SGVs bG8=', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: false,
    });
    expect(lenientSpace.ok).toBe(true);
    expect(lenientSpace.output).toBe('Hello');
    expect(lenientSpace.warnings[0]).toMatch(/Ignored 1 whitespace/);

    const badLen = runBase64('abcde', { direction: 'decode', alphabet: 'standard', padding: true, lineWrap: 0, strict: true });
    expect(badLen.ok).toBe(false);
    expect(badLen.error).toMatch(/single trailing character/i);

    const extraPad = runBase64('Zg===', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(extraPad.ok).toBe(false);
    expect(extraPad.error).toMatch(/Too many padding/i);

    const trailingChar = runBase64('Zg==a', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(trailingChar.ok).toBe(false);
    expect(trailingChar.error).toMatch(/after padding/i);

    // 'B' has a non-zero low bit in the unused 4-bit padding nibble.
    const nonCanonical = runBase64('AB==', {
      direction: 'decode',
      alphabet: 'standard',
      padding: true,
      lineWrap: 0,
      strict: true,
    });
    expect(nonCanonical.ok).toBe(false);
    expect(nonCanonical.error).toMatch(/Non-canonical trailing bits/i);
  });

  it('refuses silent UTF-8 replacement in strict mode and warns explicitly in lenient mode', () => {
    const strict = runBase64('////', { direction: 'decode', alphabet: 'standard', padding: true, lineWrap: 0, strict: true });
    expect(strict.ok).toBe(false);
    expect(strict.binaryWarning).toBe(true);
    expect(strict.error).toMatch(/not valid UTF-8/i);
    expect(strict.output).toBe('');

    const lenient = runBase64('////', { direction: 'decode', alphabet: 'standard', padding: true, lineWrap: 0, strict: false });
    expect(lenient.ok).toBe(true);
    expect(lenient.binaryWarning).toBe(true);
    expect(lenient.warnings[0]).toMatch(/U\+FFFD/);
  });

  it('enforces the 2 MiB input limit', () => {
    const huge = 'a'.repeat(BASE64_MAX_INPUT_BYTES + 1);
    const res = runBase64(huge);
    expect(res.ok).toBe(false);
    expect(res.error).toMatch(/2 MiB/);
  });
});

describe('merged navigation mapping', () => {
  it('keeps JSON Studio at row 1 and Email Sandbox at row 7 with all 8 shortcuts intact', () => {
    expect(DEV_TOOLS.map((t) => t.id)).toEqual([
      'structured',
      'text',
      'utilities',
      'logs-env',
      'http-jwt',
      'design',
      'email',
      'codes',
    ]);
    expect(workspaceGroupForTool('structured')).toBe('json');
    expect(workspaceGroupForTool('codegen')).toBe('json');
    expect(workspaceGroupForTool('text')).toBe('text-utilities');
    expect(workspaceGroupForTool('utilities')).toBe('text-utilities');
    expect(workspaceGroupForTool('logs-env')).toBe('diagnostics');
    expect(workspaceGroupForTool('http-jwt')).toBe('diagnostics');
    expect(workspaceGroupForTool('design')).toBe('design');
    expect(workspaceGroupForTool('email')).toBe('email');
    expect(workspaceGroupForTool('codes')).toBe('codes');
    expect(TEXT_UTILITIES_MODES.map((m) => m.id)).toEqual(['transform', 'lines', 'regex', 'uuid', 'timestamp', 'cron']);
    expect(DIAGNOSTICS_MODES.map((m) => m.id)).toEqual(['logs', 'env-compare', 'har', 'jwt']);
  });

  it('finds the updated tools by the tasks in their guides', () => {
    for (const [query, tool] of [
      ['pipeline', 'text'],
      ['UUID v7', 'utilities'],
      ['log filter', 'logs-env'],
      ['large logs', 'logs-env'],
      ['windows-1252', 'text'],
      ['printable PDF labels', 'codes'],
      ['JWT decoder', 'http-jwt'],
      ['CSS units', 'design'],
      ['check image', 'codes'],
      ['batch', 'codes'],
    ] as const) {
      expect(
        findTools(query).map((t) => t.id),
        query,
      ).toContain('developer-tools');
      expect(
        searchDevTools(query).map((t) => t.id),
        query,
      ).toContain(tool);
    }
  });

  it('remembers compatible modes and resolves task search phrases explicitly', () => {
    expect(compatibleTextUtilitiesMode('text', 'regex')).toBe('transform');
    expect(compatibleTextUtilitiesMode('text', 'lines')).toBe('lines');
    expect(compatibleTextUtilitiesMode('utilities', 'lines')).toBe('regex');
    expect(compatibleTextUtilitiesMode('utilities', 'cron')).toBe('cron');
    expect(compatibleDiagnosticsMode('logs-env', 'jwt')).toBe('env-compare');
    expect(compatibleDiagnosticsMode('http-jwt', 'logs')).toBe('jwt');

    expect(resolveTaskSearch('text', 'base64')).toEqual({ kind: 'text-utilities', mode: 'transform', transform: 'base64' });
    expect(resolveTaskSearch('text', 'sort lines')).toEqual({ kind: 'text-utilities', mode: 'lines' });
    expect(resolveTaskSearch('utilities', 'cron')).toEqual({ kind: 'text-utilities', mode: 'cron' });
    expect(resolveTaskSearch('http-jwt', 'jwt')).toEqual({ kind: 'diagnostics', mode: 'jwt' });
    expect(resolveTaskSearch('logs-env', 'logs')).toEqual({ kind: 'diagnostics', mode: 'logs' });
  });
});

describe('Text & Encoding Base64 workflow and merged mode bars', () => {
  it('completes open, encode, use-as-input, decode, undo, copy, save and clear', async () => {
    const w = mount(DevToolsView, { props: { id: 'ws-test', initialTool: 'text' } });
    expect(unsaved.get('ws-test')!()).toBe(false);

    // Open file via broker handle (no path shown in page).
    await w.get('button[aria-label="Open"]').trigger('click');
    await flushPromises();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('Hello café!');
    expect(w.text()).toContain('sample.txt');
    expect(unsaved.get('ws-test')!()).toBe(true);

    const encoded = w.get('[data-testid="preview-output"]').text();
    expect(encoded).toBe('SGVsbG8gY2Fmw6kh');

    // Explicit copy and save match the displayed output and pass the opened handle for collision safety.
    await w.get('[data-testid="copy-output-btn"]').trigger('click');
    await w.get('[data-testid="save-output-btn"]').trigger('click');
    await flushPromises();
    expect(mockBridge.copied).toEqual([encoded]);
    const saveCall = mockBridge.calls.find(([name, args]) => name === 'runTool' && args?.kind === 'devtools.save');
    expect(saveCall?.[1].handles).toEqual(['file-h1']);
    expect(saveCall?.[1].params.content).toBe(encoded);

    // Use as input flips Encode -> Decode and round-trips cleanly.
    await w.get('[data-testid="use-as-input-btn"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="b64-decode-btn"]').attributes('aria-pressed')).toBe('true');
    expect(w.get('[data-testid="preview-output"]').text()).toBe('Hello café!');

    // Undo restores the original input and direction.
    await w.get('[data-testid="undo-btn"]').trigger('click');
    await nextTick();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('Hello café!');
    expect(w.get('[data-testid="b64-encode-btn"]').attributes('aria-pressed')).toBe('true');

    // Clear removes draft and Undo restores it.
    await w.get('button[aria-label="Clear"]').trigger('click');
    await nextTick();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('');
    await w.get('[data-testid="undo-btn"]').trigger('click');
    await nextTick();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('Hello café!');
    w.unmount();
  });

  it('pauses live preview, disables stale output actions and updates on Process', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'text' } });
    await w.get('#u03-input').setValue('abc');
    expect(w.get('[data-testid="preview-output"]').text()).toBe('YWJj');

    await w.get('[data-testid="live-toggle"]').setValue(false);
    await w.get('#u03-input').setValue('xyz');
    await nextTick();

    expect(w.get('[data-testid="devtools-status"]').text()).toContain('Preview paused');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    expect(w.get('[data-testid="save-output-btn"]').attributes('disabled')).toBeDefined();
    expect(w.get('[data-testid="use-as-input-btn"]').attributes('disabled')).toBeDefined();

    await w.get('[data-testid="process-btn"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="preview-output"]').text()).toBe('eHl6');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeUndefined();
    w.unmount();
  });

  it('closes Find and Options on Escape before restoring an expanded workspace', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'text' } });
    await w.get('button[aria-label="Expand workspace"]').trigger('click');
    expect(w.get('#devtool-panel').classes()).toContain('expanded');

    await w.get('[data-testid="options-btn"]').trigger('click');
    expect(w.find('[data-testid="options-panel"]').exists()).toBe(true);

    await w.get('button[aria-label="Find"]').trigger('click');
    expect(w.find('[data-testid="finder-panel"]').exists()).toBe(true);

    await w.get('#u03-input').trigger('keydown', { key: 'Escape' });
    expect(w.find('[data-testid="finder-panel"]').exists()).toBe(false);
    expect(w.find('[data-testid="options-panel"]').exists()).toBe(true);
    expect(w.get('#devtool-panel').classes()).toContain('expanded');

    await w.get('#u03-input').trigger('keydown', { key: 'Escape' });
    expect(w.find('[data-testid="options-panel"]').exists()).toBe(false);
    expect(w.get('#devtool-panel').classes()).toContain('expanded');

    await w.get('#u03-input').trigger('keydown', { key: 'Escape' });
    expect(w.get('#devtool-panel').classes()).not.toContain('expanded');
    w.unmount();
  });

  it('keeps separate drafts across Lines and Regex and re-masks revealed secrets when leaving Diagnostics modes', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'text' } });

    // Edit Transform draft, then switch to Lines and edit Lines draft.
    await w.get('#u03-input').setValue('transform-draft');
    await w.get('[data-testid="mode-tab-lines"]').trigger('click');
    await nextTick();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('');
    await w.get('#u03-input').setValue('pear\napple\npear');
    expect(w.get('[data-testid="preview-output"]').text()).toBe('apple\npear');

    // Clicking Regex selects sidebar row 3 (utilities).
    await w.get('[data-testid="mode-tab-regex"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="tool-tab-utilities"]').attributes('aria-selected')).toBe('true');
    expect(w.get('[data-testid="tool-tab-text"]').attributes('aria-selected')).toBe('false');

    // Clicking Transform selects sidebar row 2 (text) and restores the Transform draft.
    await w.get('[data-testid="mode-tab-transform"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="tool-tab-text"]').attributes('aria-selected')).toBe('true');
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('transform-draft');

    // Returning to Lines restores the Lines draft.
    await w.get('[data-testid="mode-tab-lines"]').trigger('click');
    await nextTick();
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('pear\napple\npear');

    // Reveal secrets in .env Compare, switch to HAR Inspector, and return — reveal must be reset!
    await w.get('[data-testid="tool-tab-logs-env"]').trigger('click');
    await w.get('[data-testid="env-reveal-checkbox"]').setValue(true);
    expect((w.vm as any).u05RevealSecrets).toBe(true);

    await w.get('[data-testid="mode-tab-har"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="tool-tab-http-jwt"]').attributes('aria-selected')).toBe('true');
    expect((w.vm as any).u05RevealSecrets).toBe(false);

    await w.get('[data-testid="mode-tab-env-compare"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="tool-tab-logs-env"]').attributes('aria-selected')).toBe('true');
    expect((w.vm as any).u05RevealSecrets).toBe(false);
    w.unmount();
  });

  it('resizes the split divider with keyboard arrows', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'text' } });
    const divider = w.get('[role="separator"][aria-label="Resize input"]');
    expect(Number(divider.attributes('aria-valuenow'))).toBe(48);
    await divider.trigger('keydown', { key: 'ArrowRight' });
    expect(Number(divider.attributes('aria-valuenow'))).toBe(51);
    await divider.trigger('keydown', { key: 'ArrowLeft' });
    expect(Number(divider.attributes('aria-valuenow'))).toBe(48);
    w.unmount();
  });

  it('preserves typed search filtering and activates exact task mode only on click', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'text' } });
    await w.get('#u03-input').setValue('keep-me');
    await w.get('[data-testid="mode-tab-lines"]').trigger('click');
    await nextTick();

    // Typing "base64" filters the sidebar without changing the active draft or mode.
    await w.get('#devtools-search').setValue('base64');
    await nextTick();
    expect(w.get('[data-testid="mode-tab-lines"]').attributes('aria-selected')).toBe('true');

    // Activating the shortcut jumps to Base64 Transform.
    await w.get('[data-testid="tool-tab-text"]').trigger('click');
    await nextTick();
    expect(w.get('[data-testid="mode-tab-transform"]').attributes('aria-selected')).toBe('true');
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('keep-me');
    w.unmount();
  });
});

describe('Isolation between Developer Tools drafts', () => {
  it('clears only the active utility and displays transferred seconds without losing a draft', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'utilities' } });
    const tab = (name: string) => w.get('[data-testid="mode-tab-' + name + '"]').trigger('click');
    await w.get('#u04-input').setValue('keep this draft');
    await tab('uuid');
    await w.get('button[aria-label="Clear"]').trigger('click');
    await tab('regex');
    expect((w.get('#u04-input').element as HTMLTextAreaElement).value).toBe('keep this draft');
    await tab('timestamp');
    await w.get('#u04-unit').setValue('milliseconds');
    await w.get('#u04-ts').setValue('1735689600000');
    await w.get('[data-testid="tool-tab-http-jwt"]').trigger('click');
    await w.get('[data-testid="load-example-btn"]').trigger('click');
    await w.get('.jwt-summary button').trigger('click');
    await flushPromises();
    expect((w.get('#u04-unit').element as HTMLSelectElement).value).toBe('seconds');
    expect(w.get('[data-testid="preview-output"]').text()).toContain('2027-01-01');
    await w.get('[data-testid="restore-time"]').trigger('click');
    expect((w.get('#u04-ts').element as HTMLInputElement).value).toBe('1735689600000');
    expect((w.get('#u04-unit').element as HTMLSelectElement).value).toBe('milliseconds');
    w.unmount();
  });
  it('never copies or saves an earlier HTML draft from invalid contrast controls', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'design' } });
    await w.get('[data-testid="mode-tab-html-render"]').trigger('click');
    await w.get('#u07-markup').setValue('<p>private draft</p>');
    await w.get('[data-testid="mode-tab-contrast"]').trigger('click');
    await w.get('#u07-fg').setValue('invalid');
    expect(w.text()).not.toContain('private draft');
    for (const action of ['copy', 'save'])
      expect(w.get('[data-testid="' + action + '-output-btn"]').attributes('disabled')).toBeDefined();
    w.unmount();
  });
  it('conceals the token again and reports dates outside the supported range', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'http-jwt' } });
    await w.get('[data-testid="load-example-btn"]').trigger('click');
    await w.get('.dt-actions input[type=checkbox]').setValue(true);
    await w.get('[data-testid="mode-tab-har"]').trigger('click');
    await w.get('[data-testid="mode-tab-jwt"]').trigger('click');
    expect(w.get('#u06-jwt').classes()).toContain('concealed');
    await w.get('#u06-jwt').setValue('e30.' + btoa('{"exp":1000000000000000}').replace(/=+$/, '') + '.example');
    expect(w.text()).toContain('out of range');
    w.unmount();
  });
  it('resets HAR paging and displays the selected query and timing separately', async () => {
    const w = mount(DevToolsView, { props: { initialTool: 'http-jwt' } });
    await w.get('[data-testid="mode-tab-har"]').trigger('click');
    const entries = Array.from({ length: 105 }, (_, i) => ({
      request: { method: 'GET', url: 'https://example.test/items/' + i + '?page=2' },
      response: { status: 200 },
      time: 41,
      timings: { wait: 40, receive: 1 },
    }));
    await w.get('#u06-har').setValue(JSON.stringify({ log: { entries } }));
    const press = async (label: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === label)!
        .trigger('click');
    await press('Next');
    await w.get('input[aria-label="Find requests"]').setValue('/items/104');
    expect(w.findAll('.click-row')).toHaveLength(1);
    await press('Query');
    expect(w.get('.detail-body').text()).toContain('page=2');
    await press('Timing');
    expect(w.get('.detail-body').text()).toContain('wait');
    expect(w.get('.detail-body').text()).toContain('40 ms');
    w.unmount();
  });
});
