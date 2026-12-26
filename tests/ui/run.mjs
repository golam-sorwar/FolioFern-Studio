/**
 * Complete workflows through the real page, broker and workers, driven in Chromium.
 * `node tests/ui/run.mjs [name…]`. Set FF_SHOTS to a folder to keep screenshots.
 * Every flow also fails on a script error, a blocked style, or a request that leaves this computer.
 */
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch, root } from './app.mjs';

const shots = process.env.FF_SHOTS;
const digest = (f) => createHash('sha256').update(readFileSync(f)).digest('hex');

const helpers = (app) => {
  const { page } = app;
  const view = () => page.locator('.host:visible');
  return {
    ...app,
    view,
    shot: async (name) => shots && page.screenshot({ path: join(shots, `${name}.png`) }),
    /** The start page of Markdown Studio, or its next tab. */
    studio: async () => {
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type('Markdown Studio');
      await page.waitForTimeout(150);
      await page.keyboard.press('Enter');
      await view().getByRole('heading', { level: 1, name: 'Markdown Studio' }).waitFor();
    },
    /** Opens a tool the way a person would: through the search box. */
    tool: async (name, heading = name, level = 1) => {
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type(name);
      await page.waitForTimeout(150);
      await page.keyboard.press('Enter');
      await view().getByRole('heading', { level, name: heading }).waitFor();
    },
    choose: async (...files) => {
      await app.answer(...files);
      await view()
        .getByRole('button', { name: /^Choose (files|a file)$/ })
        .click();
    },
    press: (name) => view().getByRole('button', { name, exact: true }).click(),
    saveAs: async (name) => {
      await view().getByText('Ready to save').waitFor({ timeout: 60000 });
      await app.answer(join(app.out, name));
      await view().getByRole('button', { name: 'Save as…' }).click();
      await view().getByText('Saved', { exact: true }).waitFor();
      return join(app.out, name);
    },
    /**
     * Waits until a message was shown. A message leaves after five seconds, so the page's own record is read instead
     * of the screen.
     */
    told: async (match, wait = 30000) => {
      const from = app.notices.length;
      const matches = (n) => (match instanceof RegExp ? match.test(n) : n.includes(match));
      for (const end = Date.now() + wait; Date.now() < end; await page.waitForTimeout(100))
        if (app.notices.slice(from).some(matches)) return;
      assert.fail(`never said: ${match}`);
    },
  };
};

async function until(test, what, tries = 60) {
  for (let i = 0; i < tries; i++) {
    if (await test()) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(`never happened: ${what}`);
}

/** A certificate `ada.p12` made for one run, with the password `synthetic`. */
function certificate(dir) {
  const ssl = (...args) => execFileSync('openssl', args, { cwd: dir, stdio: 'ignore' });
  ssl(
    ...['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', 'k.pem', '-out', 'c.pem'],
    ...['-days', '9', '-subj', '/CN=Ada Example'],
  );
  ssl('pkcs12', '-export', '-inkey', 'k.pem', '-in', 'c.pem', '-out', 'ada.p12', '-passout', 'pass:synthetic');
}

/** A document of one page with a very large part inside, so that work on it takes a while. */
function heavyDocument(file) {
  const parts = [Buffer.from('%PDF-1.7\n')];
  const starts = [];
  let at = parts[0].length;
  const add = (...b) => {
    starts.push(at);
    for (const x of [`${starts.length} 0 obj\n`, ...b, '\nendobj\n'].map((x) => Buffer.from(x))) {
      parts.push(x);
      at += x.length;
    }
  };
  const words = 'BT /F 14 Tf 60 700 Td (A deed that takes a while to sign) Tj ET';
  const large = Buffer.alloc(96 << 20, 'QuireHut');
  add('<</Type/Catalog/Pages 2 0 R/MadeUp 6 0 R>>');
  add('<</Type/Pages/Count 1/Kids[3 0 R]>>');
  add('<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>');
  add(`<</Length ${words.length}>>stream\n${words}\nendstream`);
  add('<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>');
  add(`<</Length ${large.length}>>stream\n`, large, '\nendstream');
  const list = starts.map((n) => `${String(n).padStart(10, '0')} 00000 n \n`).join('');
  const size = starts.length + 1;
  parts.push(
    Buffer.from(`xref\n0 ${size}\n0000000000 65535 f \n${list}trailer<</Size ${size}/Root 1 0 R>>\nstartxref\n${at}\n%%EOF\n`),
  );
  writeFileSync(file, Buffer.concat(parts));
}

/** Everything that can be pressed lies inside of the window, or inside of something that scrolls. */
async function reachable(page, what) {
  await page.waitForTimeout(300);
  const out = await page.evaluate(() =>
    [...document.querySelectorAll('button, input, select, textarea, [role=tab]')]
      .filter((e) => {
        const b = e.getBoundingClientRect();
        if (!e.checkVisibility() || !b.width || (b.left >= 0 && b.right <= innerWidth + 0.5)) return false;
        for (let p = e.parentElement; p; p = p.parentElement)
          if (/auto|scroll/.test(getComputedStyle(p).overflowX) && p.scrollWidth > p.clientWidth) return false;
        return true;
      })
      .map((e) => `${e.getAttribute('aria-label') ?? e.textContent.trim()} ends at ${Math.round(e.getBoundingClientRect().right)}`),
  );
  assert.deepEqual(out, [], what);
}

const flows = {
  async 'json-studio'({ page, answer, out, tool, view, press, shot }) {
    await tool('Developer Tools');
    const studio = view().getByRole('region', { name: 'JSON Studio' });
    const input = studio.getByLabel('Input JSON', { exact: true });
    const result = studio.getByLabel('Result', { exact: true });
    const original = '{"orders":[{"id":9007199254740993,"name":"Atlas"},{"id":1.0,"name":"Luna"}]}';
    const file = join(out, 'orders.json');
    writeFileSync(file, original);
    await answer(file);
    await press('Open');
    await studio.getByText('✓ Valid JSON').waitFor();
    assert.equal(await input.inputValue(), original);
    await press('Minify');
    assert.equal(await result.inputValue(), original);
    await press('Beautify');
    await press('Expand workspace');
    await page.waitForFunction(() => document.getElementById('devtool-panel')?.clientWidth === innerWidth);
    const navigation = page.locator('.app > .side, .app > .skip, .app > .main > .tabs');
    assert.equal(await navigation.count(), 3);
    for (const control of await navigation.all()) assert.ok(await control.isHidden(), 'Expanded workspace hides background navigation from the keyboard');
    await shot('studio-expanded');
    await input.press('Escape');
    for (const control of await navigation.all()) assert.ok(await control.isVisible(), 'Restore brings navigation back');
    assert.equal(await input.inputValue(), original);
    await shot('studio-format');
    await press('Tree');
    await studio.getByRole('button', { name: /orders.*array/ }).click();
    await press('Generate from selection');
    assert.match(await result.inputValue(), /id: number/);
    await press('Dart');
    assert.match(await result.inputValue(), /class InvoiceRecord/);
    await press('Format');
    await press('Compare');
    await studio.getByLabel('Compare against JSON').fill(original.replace('1.0', '1'));
    await studio.getByText('No differences.').waitFor();
    await studio.getByLabel('Comparison', { exact: true }).selectOption({ label: 'As written' });
    await studio.getByRole('button', { name: 'Next difference' }).waitFor();
    await press('Format');
    await input.fill("{name:'Atlas',}");
    await press('Review fixes');
    await press('Apply fixes');
    assert.deepEqual(JSON.parse(await input.inputValue()), { name: 'Atlas' });
    await press('Undo');
    assert.equal(await input.inputValue(), "{name:'Atlas',}");
    await input.fill(original);
    await press('Convert');
    await studio.getByLabel('Other format').selectOption('xml');
    await result.waitFor();
    assert.match(await result.inputValue(), /<id type="number">9007199254740993/);
    await press('Use as input');
    await page.waitForFunction(() => document.querySelector('#studio-result')?.value.includes('"orders"'));
    assert.match(await result.inputValue(), /9007199254740993/);
    await press('Format');
    await press('Load example');
    await press('Table');
    await studio.getByRole('cell', { name: 'Atlas' }).waitFor();
    await studio.getByLabel('Filter rows').fill('Luna');
    const dest = join(out, 'records.csv');
    await answer(dest);
    await press('Save…');
    await studio.getByText('Saved output locally.').waitFor();
    assert.match(readFileSync(dest, 'utf8'), /Luna/);
    assert.doesNotMatch(readFileSync(dest, 'utf8'), /Atlas/);
    assert.equal(readFileSync(file, 'utf8'), original);
    await press('Graph');
    await press('Fit');
    await shot('studio-graph');
    await studio.getByLabel('Search keys and values').fill('Atlas');
    await studio.getByRole('button', { name: /name.*Atlas/ }).click();
    await press('Tree');
    await press('Edit');
    await studio.getByLabel('JSON value', { exact: true }).fill('"Argo"');
    await press('Apply edit');
    assert.equal(JSON.parse(await input.inputValue())[0].name, 'Argo');
    await press('Undo');
    assert.equal(JSON.parse(await input.inputValue())[0].name, 'Atlas');
    await page.setViewportSize({ width: 1024, height: 640 });
    await press('Format');
    await reachable(page, 'JSON Studio fits the minimum window');
    await shot('studio-small');
    await press('Options');
    await studio.getByLabel('Short arrays inline').check();
    await reachable(page, 'Formatting controls fit the minimum window');
    await press('Done');
    await input.press('ControlOrMeta+f');
    await studio.getByLabel('Find text').fill('Atlas');
    await studio.getByLabel('Replace with').fill('Argo');
    await press('Replace all');
    assert.equal(JSON.parse(await input.inputValue())[0].name, 'Argo');
    await studio.getByLabel('Find text').press('Escape');
    await input.fill(JSON.stringify(Array.from({ length: 600 }, (_, i) => ({ id: i }))));
    await studio.getByText('✓ Valid JSON').waitFor();
    assert.equal(JSON.parse(await result.inputValue()).length, 600);
    await input.fill('{"last":true}');
    assert.deepEqual(JSON.parse(await result.inputValue()), { last: true });
  },
  async 'developer-tools'({ page, answer, out, tool, view, press }) {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await tool('Developer Tools');
    await view().getByTestId('tool-tab-http-jwt').click();
    await view().getByRole('tab', { name: 'HAR Inspector', exact: true }).click();
    const entries = Array.from({ length: 501 }, (_, i) => ({
      request: { method: 'GET', url: '/items/' + i + '?token=PRIVATE_QUERY' },
      response: { status: 200 },
    }));
    entries[0].request.headers = [
      ...Array.from({ length: 200 }, (_, i) => ({ name: 'X-Count', value: String(i) })),
      { name: 'Referer', value: 'https://example.test/?access_token=PRIVATE_REF' },
    ];
    entries[500].response.headers = [{ name: 'Location', value: '../next?code=PRIVATE_REDIRECT' }];
    entries[500].response.content = { text: 'PRIVATE_BODY' };
    const input = view().getByLabel('Local HAR JSON');
    await input.fill(JSON.stringify({ log: { entries } }));
    await view().getByTestId('har-mask-summary').filter({ hasText: 'Processed 501 entries and 202 headers' }).waitFor();
    const seen = [];
    for (let i = 0; i <= 5; i++) {
      if (i) await press('Next');
      const text = await view().getByTestId('preview-output').innerText();
      assert.doesNotMatch(text, /PRIVATE_/);
      seen.push(...JSON.parse(text));
    }
    assert.equal(seen.length, entries.length);
    assert.equal(seen[0].requestHeaders.length, 201);
    assert.equal(seen[0].requestHeaders[200].masked, true);
    assert.equal(seen[500].responseHeaders[0].masked, true);
    assert.ok(seen[500].url.startsWith('/items/500?'));
    assert.equal(await view().getByRole('button', { name: 'Next', exact: true }).isDisabled(), true);
    await view().getByTestId('har-reveal-secrets').check();
    await view().getByTestId('har-reveal-bodies').check();
    await view().getByTestId('preview-output').filter({ hasText: 'PRIVATE_BODY' }).waitFor();
    await view().getByTestId('copy-output-btn').click();
    await view().getByTestId('devtools-status').filter({ hasText: 'Copied masked report' }).waitFor();
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    assert.doesNotMatch(copied, /PRIVATE_/);
    assert.deepEqual(JSON.parse(copied), seen);
    const file = join(out, 'safe.txt');
    await answer(file);
    await view().getByTestId('save-output-btn').click();
    await view().getByTestId('devtools-status').filter({ hasText: 'Saved output locally.' }).waitFor();
    assert.equal(readFileSync(file, 'utf8'), copied);
    await press('Clear');
    assert.equal(await input.inputValue(), '');
    assert.equal(await view().getByTestId('copy-output-btn').isDisabled(), true);
    await view().getByTestId('tool-tab-design').click();
    await view().getByRole('tab', { name: 'HTML Preview', exact: true }).click();
    await view()
      .getByLabel('HTML snippet', { exact: true })
      .fill('<h3 style="color:rgb(200, 0, 0)">Rendered card</h3><script>alert(1)</script>');
    const inner = view().getByTestId('html-preview').contentFrame();
    const heading = inner.getByRole('heading', { name: 'Rendered card' });
    await heading.waitFor();
    assert.equal(await heading.evaluate((el) => getComputedStyle(el).color), 'rgb(200, 0, 0)');
    assert.equal(await inner.locator('script').count(), 0);
    await view().getByLabel('Compare', { exact: true }).check();
    const frames = view().getByTestId('html-preview-stage').locator('iframe');
    await frames.nth(1).waitFor();
    assert.deepEqual(await frames.evaluateAll((items) => items.map((frame) => frame.clientWidth)), [1024, 375]);
    await view().getByTestId('tool-tab-codes').click();
    await press('Load example');
    await view().getByTestId('code-image').waitFor();
    await view().getByText(/468 px total/).waitFor();
    await press('Link or text');
    await view().locator('#u08-url').fill('Offline example');
    await view().getByTestId('code-image').waitFor();
    const png = join(out, 'example.png');
    await answer(png);
    await view().getByTestId('save-png-btn').click();
    await until(() => existsSync(png), 'save code');
    const before = digest(png);
    await view().getByTestId('mode-tab-check').click();
    await answer(png);
    await press('Open image');
    await view().getByTestId('reading-status').filter({ hasText: 'Matches Create' }).waitFor();
    assert.equal(digest(png), before);
  },

  async 'text-base64'({ page, answer, out, tool, view, press, shot }) {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await tool('Developer Tools');
    await view().getByTestId('tool-tab-text').click();
    const ws = view().getByRole('region', { name: 'Text & Encoding' });
    await ws.waitFor();

    const original = 'QuireHut — offline tools & café 100% local';
    const src = join(out, 'message.txt');
    writeFileSync(src, original);
    const before = digest(src);
    await answer(src);
    await ws.getByRole('button', { name: 'Open', exact: true }).click();
    const input = ws.getByLabel('Input text', { exact: true });
    await until(async () => (await input.inputValue()) === original, 'open the UTF-8 sample');
    assert.equal(await input.inputValue(), original);

    const expected = Buffer.from(original, 'utf8').toString('base64');
    const result = ws.getByTestId('preview-output');
    assert.equal(await result.innerText(), expected);
    await shot('base64-regular');

    // Save encoded result and verify bytes independently while original stays untouched.
    const dest = join(out, 'message-base64.txt');
    await answer(dest);
    await ws.getByTestId('save-output-btn').click();
    await ws.getByTestId('devtools-status').filter({ hasText: 'Saved output locally.' }).waitFor();
    assert.equal(readFileSync(dest, 'utf8'), expected);
    assert.equal(digest(src), before);

    // Explicit copy writes the displayed output.
    await ws.getByTestId('copy-output-btn').click();
    await ws.getByTestId('devtools-status').filter({ hasText: 'Copied output' }).waitFor();
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), expected);

    // Use as input flips Encode -> Decode and round-trips exactly.
    await ws.getByTestId('use-as-input-btn').click();
    assert.equal(await ws.getByTestId('b64-decode-btn').getAttribute('aria-pressed'), 'true');
    assert.equal(await result.innerText(), original);

    // Undo restores the original input and direction.
    await ws.getByTestId('undo-btn').click();
    assert.equal(await input.inputValue(), original);
    assert.equal(await ws.getByTestId('b64-encode-btn').getAttribute('aria-pressed'), 'true');

    // Pause Live preview, edit, verify actions disable, then Process updates them.
    await ws.getByTestId('live-toggle').uncheck();
    await input.fill('Pause test');
    await ws.getByTestId('devtools-status').filter({ hasText: 'Preview paused' }).waitFor();
    assert.equal(await ws.getByTestId('copy-output-btn').isDisabled(), true);
    assert.equal(await ws.getByTestId('save-output-btn').isDisabled(), true);
    await ws.getByTestId('process-btn').click();
    assert.equal(await result.innerText(), Buffer.from('Pause test', 'utf8').toString('base64'));
    await ws.getByTestId('live-toggle').check();

    // Strict invalid UTF-8 decoding reports error without silent replacement characters.
    await ws.getByTestId('b64-decode-btn').click();
    await input.fill('////');
    await ws.getByTestId('transform-error').filter({ hasText: /not valid UTF-8/i }).waitFor();
    assert.equal(await ws.getByTestId('copy-output-btn').isDisabled(), true);

    // Restore original encode state and check separate drafts across merged modes.
    await ws.getByTestId('b64-encode-btn').click();
    await input.fill(original);
    await ws.getByTestId('mode-tab-lines').click();
    assert.equal(await input.inputValue(), '');
    await input.fill(' pear \napple\npear');
    await ws.getByTestId('mode-tab-regex').click();
    assert.equal(await view().getByTestId('tool-tab-utilities').getAttribute('aria-selected'), 'true');
    await view().getByTestId('mode-tab-transform').click();
    assert.equal(await view().getByTestId('tool-tab-text').getAttribute('aria-selected'), 'true');
    assert.equal(await input.inputValue(), original);

    // Minimum desktop window + expanded workspace + Escape order.
    await page.setViewportSize({ width: 1024, height: 640 });
    await reachable(page, 'Text & Encoding fits the minimum window');
    await shot('base64-small');
    await press('Expand workspace');
    await page.waitForFunction(() => document.getElementById('devtool-panel')?.clientWidth === innerWidth);
    await ws.getByTestId('options-btn').click();
    await ws.getByTestId('options-panel').waitFor();
    await shot('base64-expanded');
    await input.press('Escape');
    await ws.getByTestId('options-panel').waitFor({ state: 'detached' });
    assert.equal(await view().locator('#devtool-panel.expanded').count(), 1);
    await input.press('Escape');
    assert.equal(await view().locator('#devtool-panel.expanded').count(), 0);
  },

  async 'developer-files'({ page, answer, out, tool, view, press, shot }) {
    await tool('Developer Tools');
    const ws = view();
    const status = ws.getByTestId('devtools-status');
    await ws.getByTestId('tool-tab-codes').click();
    await ws.getByTestId('mode-tab-batch').click();
    const csv = join(out, 'items.csv');
    const labels = Array.from({ length: 10 }, (_, n) =>
      (n === 2 || n === 5 ? '4006381333932' : '4006381333931') + ',Item ' + (n + 1) + ',1');
    writeFileSync(csv, ['payload,label,copies', ...labels].join('\n'));
    const original = digest(csv);
    await answer(csv);
    await press('Open CSV or JSON…');
    const skip = ws.getByLabel('Export valid rows only', { exact: false });
    await skip.waitFor();
    assert.equal(await ws.getByRole('button', { name: 'Export PDF…' }).isDisabled(), true);
    await skip.check();
    await ws.getByText('Page 1 of 2').waitFor();
    await shot('labels');
    const pdf = join(out, 'labels.pdf');
    await answer(pdf);
    await press('Export PDF…');
    await status.filter({ hasText: 'Saved 8 labels on 2 PDF pages. Excluded rows: 2.' }).waitFor();
    assert.equal(digest(csv), original);
    const read = (n) => execFileSync('pdftotext', ['-f', n, '-l', n, pdf, '-']).toString().match(/Item \d+/g)?.sort();
    assert.deepEqual(read('1'), ['Item 1','Item 2','Item 4','Item 5','Item 7','Item 8']);
    assert.deepEqual(read('2'), ['Item 10','Item 9']);
    const crop = join(out, 'label');
    execFileSync('pdftoppm', ['-png','-r','150','-singlefile','-x','0','-y','0','-W','620','-H','590',pdf,crop]);
    await ws.getByTestId('mode-tab-create').click();
    await press('Load example');
    await ws.getByTestId('mode-tab-check').click();
    await answer(crop + '.png');
    await press('Open image');
    await ws.getByTestId('reading-status').filter({ hasText: 'Matches Create' }).waitFor();

    await ws.getByTestId('mode-tab-batch').click();
    await ws.getByLabel('Batch code type').selectOption('qr');
    await ws.getByRole('combobox', {name:'Paper',exact:true}).selectOption('letter');
    await ws.getByLabel('First slot').fill('6');
    await ws.getByLabel('Batch records').fill(JSON.stringify([{payload:'https://example.test/',label:'Café',copies:2}]));
    await ws.getByText('Page 1 of 2').waitFor();
    const letter = join(out,'letter.pdf');
    await answer(letter);
    await press('Export PDF…');
    await until(()=>existsSync(letter),'two pages on a partially used sheet');
    assert.match(execFileSync('pdfinfo',[letter]).toString(),/Page size:\s+612 x 792 pts/);
    assert.deepEqual(execFileSync('pdftotext',[letter,'-']).toString().trim().split(/\s+/),['Café','Café']);
    // Cancel a substantial job after the worker starts. The old destination must remain intact.
    const stopped = join(out,'cancelled.pdf');
    writeFileSync(stopped,'keep this file');
    const many = join(out,'many.json');
    writeFileSync(many,JSON.stringify(Array.from({length:500},(_,i)=>({payload:'abc'.repeat(250)+i}))));
    await answer(many);
    await press('Open CSV or JSON…');
    await status.filter({hasText:'Opened many.json'}).waitFor();
    await answer(stopped);
    await press('Export PDF…');
    await press('Cancel export');
    await status.filter({hasText:'Cancelled'}).waitFor();
    assert.equal(readFileSync(stopped,'utf8'),'keep this file');
    await press('Clear');
    await ws.getByTestId('tool-tab-logs-env').click();
    await ws.getByTestId('mode-tab-logs').click();
    const log = join(out, 'large.log');
    writeFileSync(log, Buffer.from('\ufeffERROR start token=PRIVATE_TEST\r\n' +
      ('INFO ' + 'x'.repeat(100) + '\n').repeat(12000) + 'ERROR café 📚 at end\n  at test\n', 'utf16le'));
    const before = digest(log);
    await answer(log);
    await press('Open');
    const position = ws.getByTestId('log-position');
    await position.filter({ hasText: 'UTF-16 LE' }).waitFor();
    await ws.getByLabel('Level filter').selectOption('ERROR');
    await press('Find next match');
    await ws.getByText(/Lines 12002–12003/).waitFor();
    await shot('log-file');
    await press('Previous section');
    await position.filter({ hasText: /Line (?!1 )\d+ / }).waitFor();
    await press('First');
    await position.filter({ hasText: 'Line 1 ·' }).waitFor();
    const report = join(out, 'report.txt');
    await answer(report);
    await press('Save all matches…');
    await status.filter({ hasText: 'Saved 2 masked events' }).waitFor();
    const text = readFileSync(report,'utf8');
    assert.match(text, /ERROR start/);
    assert.match(text, /café 📚 at end\n  at test/);
    assert.doesNotMatch(text, /PRIVATE_TEST|INFO/);
    assert.equal(digest(log),before);
    writeFileSync(log,'changed');
    await press('Next section');
    await status.filter({ hasText: 'file changed' }).waitFor();

    await ws.getByTestId('tool-tab-text').click();
    await ws.getByTestId('options-btn').click();
    await ws.getByLabel('Open text encoding').selectOption('windows-1252');
    const legacy = join(out,'legacy.txt');
    writeFileSync(legacy,Buffer.from([0x80,13,10,0x63,0x61,0x66,0xe9]));
    await answer(legacy);
    await press('Open');
    await status.filter({hasText:'Windows-1252'}).waitFor();
    await ws.getByLabel('Save text encoding').selectOption('utf-16be');
    const converted = join(out,'converted.txt');
    await answer(converted);
    await press('Save input as…');
    await until(()=>existsSync(converted),'save big-endian text');
    assert.deepEqual(readFileSync(converted),Buffer.from('\ufeff€\r\ncafé','utf16le').swap16());
    await ws.getByLabel('Save text encoding').selectOption('iso-8859-1');
    const untouched = join(out,'unchanged.txt');
    writeFileSync(untouched,'preserved');
    await answer(untouched);
    await press('Save input as…');
    await status.filter({hasText:'cannot be saved'}).waitFor();
    assert.equal(readFileSync(untouched,'utf8'),'preserved');
    await page.setViewportSize({width:1024,height:640});
    await reachable(page,'file encoding options');
    await ws.getByTestId('tool-tab-codes').click();
    await ws.getByTestId('mode-tab-batch').click();
    await reachable(page,'sheet controls');
  },

  async 'reviewed-ledger'({ page, answer, tool, choose, press, view, home, out }) {
    const pdf = join(home, 'ledger.pdf'), xlsx = join(home, 'orders.xlsx');
    execFileSync('python3', ['-I', '-c', `
import sys, runpy
from openpyxl import Workbook
script, pdf, xlsx = sys.argv[1:]
sys.argv = [script, pdf]
rows = runpy.run_path(script)['rows']
sheet = Workbook()
sheet.active.append(['Column ' + str(i) for i in range(1, 6)])
rows[1][2] = '9007199254740999'
for row in rows: sheet.active.append(row)
sheet.active.append(['000009','', '9007199254740997', '', ''])
sheet.save(xlsx)
`, join(root, 'tests/fixtures/ledger.py'), pdf, xlsx]);
    const before = [digest(pdf), digest(xlsx)];
    await tool('Choose tables in a PDF');
    await choose(pdf);
    await press('Find tables');
    await view().getByText('1 cell to check').waitFor();
    assert.equal(await view().locator('.preview tr').count(), 62);
    await press('Open in Data Studio');
    await answer(xlsx);
    await press('Choose right file');
    await press('Match columns');
    await view().getByLabel('Key toggle for row 1', { exact: true }).check();
    await press('Compare tables');
    await view().getByText('62/62 · 63/63', { exact: true }).waitFor();
    await press('Changed (1)');
    await view().getByLabel('Decision note').fill('Checked the reference');
    await press('Accept left');
    await press('Save results');
    const report = join(out, 'exceptions.xlsx');
    await answer(report);
    await press('Save Excel workbook');
    await until(() => existsSync(report), 'exported Excel workbook');
    const entries = JSON.parse(execFileSync('python3', ['-I', '-c', `
import json,sys
from openpyxl import load_workbook
book = load_workbook(sys.argv[1])
def records(name):
    rows = list(book[name].values)
    return [dict(zip(rows[0], row)) for row in rows[1:]]
print(json.dumps(dict(exceptions=records('Exceptions'), matched=records('Matched'), decisions=records('Decisions'))))
`, report]).toString());
    assert.equal(entries.exceptions.length, 1);
    assert.equal(entries.exceptions[0].Key, '000009');
    assert.match(entries.exceptions[0]['Right Values'], /Column 3=9007199254740997/);
    assert.equal(entries.matched.length, 62);
    assert.equal(entries.decisions.length, 1);
    assert.equal(entries.decisions[0].Action, 'accept-left');
    const entry = entries.matched.find((row) => row['Entry ID'] === entries.decisions[0]['Entry ID']);
    assert.equal(entry.Key, '000000');
    assert.equal(entry.Decision, 'accept-left');
    assert.equal(entry.Note, 'Checked the reference');
    assert.match(entry['Left Values'], /Column 3=9007199254740993/);
    assert.equal(entry['Right Values'], entry['Left Values'].replace('9007199254740993', '9007199254740999'));
    assert.deepEqual([digest(pdf), digest(xlsx)], before);
  },

  async 'data-studio'({ page, answer, out, tool, view, press, crash }) {
    const source = join(out, 'right.csv');
    writeFileSync(source, 'ID,Amount\n007,10\n9007199254740993,31\n');
    const before = digest(source);
    await tool('Data Studio');
    await press('Paste cells into left table');
    const dialog = page.getByRole('dialog', { name: 'Paste cells into left table' });
    await dialog.getByLabel('Pasted cells').fill('ID\tAmount\n007\t20\n007\t10\n9007199254740993\t30');
    await dialog.getByRole('button', { name: 'Use as left table' }).click();
    await answer(source);
    await press('Choose right file');
    await view().getByText('2 rows', { exact: true }).waitFor();
    const tab = (name) => view().getByRole('tab', { name, exact: true }).click();
    await tab('Left');
    await tab('Transform (0)');
    await view().getByLabel('Transform operation').selectOption('sort');
    await view().getByLabel('Target column').selectOption('Amount');
    const checkpoint = page.waitForResponse((response) =>
      response.url().endsWith('/call') && response.request().postDataJSON()?.do === 'keepReview',
    );
    await press('Add step');
    const match = view().getByRole('button', { name: 'Match columns', exact: true });
    assert.equal(await match.isDisabled(), true);
    assert.equal(await (await checkpoint).json(), true, 'the broker retained the queued transform');
    await crash();
    await page.getByRole('heading', { name: 'Changes that weren’t saved' }).waitFor();
    await page.getByRole('button', { name: /^Open .* with its changes$/ }).click();
    await view().getByRole('tab', { name: 'Transform (1)', exact: true }).waitFor();
    await view().getByText(/Steps are unsaved/).waitFor();
    assert.equal(await match.isDisabled(), true, 'restart must not apply a queued sort');
    await press('Apply preview');
    await match.click();
    await press('Compare tables');
    await view().getByText('3/3 · 2/2', { exact: true }).waitFor();
    await press('Save results');
    const file = join(out, 'comparison.json');
    await answer(file);
    await press('Save JSON report');
    await until(() => existsSync(file), 'saved comparison');
    const { entries, summary } = JSON.parse(readFileSync(file, 'utf8'));
    assert.equal(summary.ambiguousGroups, 1);
    assert.equal(summary.changed, 1);
    assert.equal(entries.length, 2);
    const group = entries.find((e) => e.status === 'ambiguous');
    assert.deepEqual(group.leftValues, [{ ID: '007', Amount: '10' }, { ID: '007', Amount: '20' }]);
    assert.deepEqual(group.rightValues, [{ ID: '007', Amount: '10' }]);
    const changed = entries.find((e) => e.status === 'changed');
    assert.deepEqual(changed.leftValues, [{ ID: '9007199254740993', Amount: '30' }]);
    assert.deepEqual(changed.rightValues, [{ ID: '9007199254740993', Amount: '31' }]);
    assert.equal(digest(source), before);
    await tab('1. Open');
    await press('Paste cells into left table');
    await page.getByRole('dialog', { name: 'Discard your transform steps?' }).getByRole('button', { name: 'Keep reviewing' }).click();
    await view().getByText(/Steps are unsaved/).waitFor();
    await press('Undo');
    assert.equal(await match.isDisabled(), true);
    assert.equal(await view().getByRole('tab', { name: '4. Save' }).isDisabled(), true);
    await press('Redo');
    const recipe = join(out, 'steps.json');
    await answer(recipe);
    await press('Save steps');
    await until(() => existsSync(recipe), 'saved transformation recipe');
    assert.deepEqual(JSON.parse(readFileSync(recipe, 'utf8')), {
      version: 1,
      steps: [{ op: 'sort', column: 'Amount', descending: false, numeric: false }],
    });
    await answer(recipe);
    await press('Load steps');
    await view().getByText(/Steps loaded/).waitFor();
    await press('Apply preview');
    await view().getByLabel('Applied transform steps').waitFor();
    assert.equal(digest(source), before);
  },

  async updates({ page, remote }) {
    await page.setViewportSize({ width: 1024, height: 640 });
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const tab = page.getByRole('tab', { name: 'Updates', exact: true });
    await tab.focus();
    await page.keyboard.press('Enter');
    const panel = page.getByRole('tabpanel', { name: 'Updates' });
    await panel.getByText('Use the desktop app to check for updates.').waitFor();
    assert.equal(await panel.getByRole('button', { name: 'Check for updates' }).isDisabled(), true);
    for (const name of [/Check automatically/, /Download in the background/]) {
      const control = panel.getByRole('switch', { name });
      assert.equal(await control.getAttribute('aria-checked'), 'false');
      assert.equal(await control.isDisabled(), true);
    }
    await reachable(page, 'Updates');
    assert.deepEqual(remote, []);
  },

  async images({ page, answer, shot, fx, view, notices }) {
    const before = digest(join(fx, 'hills.jpg'));
    await shot('home');
    await answer('hills.jpg');
    await page
      .locator('.favs')
      .getByRole('button', { name: /Resize image/ })
      .click();
    await page.getByRole('heading', { name: 'Resize', exact: true }).waitFor();
    await page.waitForTimeout(2500);
    await shot('resize');
    await page.getByRole('tab', { name: 'Crop' }).click();
    await page.waitForTimeout(600);
    await shot('crop');
    await page.getByRole('button', { name: 'Home' }).click();
    await page
      .locator('.favs')
      .getByRole('button', { name: /Compress image/ })
      .click();
    // The open picture comes along and is shown, until another one is chosen.
    await view().locator('canvas').first().waitFor();
    assert.deepEqual(notices.filter((n) => /no longer available/.test(n)), []);
    await view().getByRole('button', { name: 'Choose another image' }).click();
    await answer('portrait.jpg');
    await view().getByRole('button', { name: 'Choose a file' }).click();
    await page.waitForTimeout(3000);
    await shot('compress');
    assert.equal(digest(join(fx, 'hills.jpg')), before, 'the original changed');
  },

  /** Curves, colours, the brush, a logo and a saved size, up to the pixels of the exported file. */
  async 'picture-studio'({ page, answer, shot, fx, out, tool, view }) {
    const tab = (name) => page.getByRole('tab', { name, exact: true }).click();
    const settle = () => page.waitForTimeout(2500);
    await answer('hills.jpg');
    await tool('Resize image', 'Resize', 2);
    await settle();
    await view().getByRole('textbox', { name: 'Width' }).fill('600');
    await view().getByRole('textbox', { name: 'Width' }).press('Enter');
    await tab('Export');
    await page.getByRole('radio', { name: 'WebP', exact: true }).click();
    const lossless = page.getByRole('switch', { name: 'Lossless' });
    const limit = view().getByRole('textbox', { name: 'Size limit', exact: true });
    await limit.fill('200');
    await limit.press('Enter');
    await lossless.click();
    await tab('Resize');
    await page.getByRole('button', { name: /^Save \d+ × \d+ for later$/ }).click();
    await page.getByLabel('Name for this size').fill('Shop picture');
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await page
      .getByRole('button', { name: /Shop picture/ })
      .first()
      .waitFor();
    await tab('Export');
    await lossless.click();
    assert.equal(await limit.inputValue(), '');
    await tab('Resize');
    await view().getByRole('button', { name: /^Shop picture/ }).click();
    await tab('Export');
    assert.equal(await lossless.getAttribute('aria-checked'), 'true');
    await tab('Resize');
    await page.getByLabel('Guides for a face').selectOption('passport');
    await settle();
    await shot('studio-size');
    await page.getByLabel('Guides for a face').selectOption('none');

    await tab('Adjust');
    await page.getByRole('button', { name: 'Add a point' }).click();
    const point = page.getByRole('button', { name: /point 2: 128 becomes/ });
    await point.focus();
    for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowUp');
    await page.getByRole('button', { name: /point 2: 128 becomes 179/ }).waitFor();
    await settle();
    await shot('studio-curve');

    await tab('Annotate');
    await page.getByRole('radio', { name: 'Picture' }).click();
    await answer('mark.png');
    await page.getByRole('button', { name: 'Choose a picture' }).click();
    await page.getByRole('slider', { name: 'Size' }).waitFor();
    await settle();
    await shot('studio-logo');

    await tab('Background');
    await page.getByRole('button', { name: 'Remove the background' }).click();
    await page.waitForTimeout(12000);
    const sheet = await page.locator('.sheet canvas').boundingBox();
    const at = (x, y) => [sheet.x + sheet.width * x, sheet.y + sheet.height * y];
    await page.getByRole('radio', { name: 'Bring back' }).click();
    await page.mouse.move(...at(0.1, 0.1));
    await page.mouse.down();
    await page.mouse.move(...at(0.3, 0.1), { steps: 5 });
    await page.mouse.up();
    await page.getByRole('button', { name: 'Remove all brush strokes' }).waitFor();
    // The strip that was painted shows again once its preview has arrived.
    await page.waitForFunction(
      () => {
        const c = document.querySelector('.sheet canvas');
        return c.getContext('2d').getImageData(c.width * 0.2, c.height * 0.1, 1, 1).data[3] === 255;
      },
      null,
      { timeout: 60000 },
    );
    await shot('studio-background');
    await page.getByRole('button', { name: 'Pick a colour from the picture' }).click();
    await page.mouse.move(...at(0.2, 0.1));
    await page.getByText(/^#[0-9a-f]{6} at \d+, \d+$/).waitFor();
    await page.mouse.click(...at(0.2, 0.1));
    await page.getByRole('radio', { name: 'Colour', exact: true, checked: true }).waitFor();

    await tab('Export');
    await page.getByRole('radio', { name: 'PNG', exact: true }).click();
    await answer(join(out, 'studio.png'));
    const save = page.getByRole('button', { name: 'Save a copy' });
    await save.click({ timeout: 90000 });
    for (let i = 0; i < 300 && !existsSync(join(out, 'studio.png')); i++) await page.waitForTimeout(100);
    const b = readFileSync(join(out, 'studio.png'));
    assert.equal(b.readUInt32BE(16), 600, 'the file has the chosen width');
  },

  /** A phone photo becomes an upload with one choice, and is compared before and after it is saved. */
  async upload({ page, answer, shot, out, log, tool, view }) {
    const photo = join(root, 'crates/imaging/tests/made/phone.heic'),
      before = digest(photo);
    await answer(photo);
    await tool('Resize image', 'Resize', 2);
    await view().getByLabel('Ready-made sizes').selectOption({ label: 'ID photo upload, 600 × 600 px JPG under 200 KB' });
    await view().getByRole('radio', { name: /Add borders/ }).click();
    await page.getByRole('button', { name: /^Save \d+ × \d+ for later$/ }).click();
    await page.getByLabel('Name for this size').fill('Visa portal');
    await page.getByRole('switch', { name: /^With format, size limit/ }).waitFor();
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await page.getByRole('button', { name: /Visa portal\s*600 × 600, JPG, up to 200 KB/ }).waitFor();
    await page.getByRole('button', { name: 'Reset' }).click();
    await page.getByRole('button', { name: /Visa portal/ }).first().click();
    const save = page.getByRole('button', { name: 'Save a copy' });
    await page.waitForFunction(() => /600 × 600/.test(document.querySelector('.host .total')?.textContent ?? ''));
    await page.locator('.total').getByText(/KB/).waitFor({ timeout: 60000 });
    await shot('upload');

    await page.getByRole('button', { name: 'Compare', exact: true }).click();
    const facts = view().locator('.facts');
    await facts.getByText(/of the pixels differ, by [\d.]+ of 255 on average/).waitFor({ timeout: 60000 });
    for (const z of [100, 200, 400]) {
      await view().getByRole('button', { name: `${z}%`, exact: true }).first().click();
      await view().getByRole('button', { name: `${z}%`, exact: true, pressed: true }).waitFor();
    }
    const both = view().locator('.compare').getByLabel('Picture area');
    // Moving one moves the other, even before the second has told that it came to the same place.
    const beside = await view().getByRole('radio', { name: 'Side by side' }).elementHandle();
    await both.first().evaluate(async (e, b) => {
      b.click();
      // Within the same frame, so both have moved before either is told.
      for (let i = 0; i < 50; i++) await null;
      e.scrollTo(150, 90);
    }, beside);
    await until(async () => (await both.count()) === 2, 'two pictures beside each other');
    await until(
      () => both.last().evaluate((e) => e.scrollLeft === 150 && e.scrollTop === 90),
      'the second picture follows the first',
    );
    await page.waitForTimeout(700);
    await shot('upload-beside');
    await view().getByRole('radio', { name: 'Difference' }).click();
    await view().getByText('Black means equal').waitFor();
    await page.waitForTimeout(700);
    await shot('upload-difference');
    await page.getByRole('button', { name: 'Edit', exact: true }).click();

    await page.getByRole('button', { name: 'Copy picture' }).click();
    await until(async () => (await log()).some((l) => l.startsWith('picture 600 600 [255, 255, 255, 255]')), 'the picture is copied');
    await page.getByRole('button', { name: 'Copy file' }).click();
    await until(async () => (await log()).some((l) => /^file .*phone-600x600\.jpg$/.test(l)), 'the file is copied');

    const to = join(out, 'upload.jpg');
    await answer(to);
    await save.click();
    await until(() => existsSync(to), 'the upload is saved', 300);
    // An independent reader looks at the saved file.
    const said = execFileSync('python3', [
      '-I',
      '-c',
      `import sys, os
from PIL import Image
i = Image.open(sys.argv[1]); i.load()
print(i.format, *i.size, os.path.getsize(sys.argv[1]) < 200000, len(i.getexif()), b'Exif' in open(sys.argv[1], 'rb').read(), min(i.getpixel((5, 300))) >= 253)`,
      to,
    ]);
    assert.equal(String(said).trim(), 'JPEG 600 600 True 0 False True');
    assert.equal(digest(photo), before, 'the original changed');
  },

  /** A green wall goes by its colour, with every kind of new background. */
  async wall({ page, answer, shot, fx, out, tool, view }) {
    await answer('wall.png');
    await tool('Resize image', 'Resize', 2);
    await page.getByRole('tab', { name: 'Background', exact: true }).click();
    await shot('wall-start');
    await page.getByRole('button', { name: 'Remove a green or blue wall' }).click();
    const seen = (x, y) =>
      page.evaluate(
        ([x, y]) => {
          const c = document.querySelector('.sheet canvas');
          return [...c.getContext('2d').getImageData(c.width * x, c.height * y, 1, 1).data];
        },
        [x, y],
      );
    const turns = (test, what) => until(async () => test(await seen(0.03, 0.05)), what, 300);
    await turns((p) => p[3] === 0, 'the wall is gone');
    assert.equal((await seen(0.5, 0.6))[3], 255);
    await page.waitForTimeout(500);
    await shot('wall-clear');
    const fill = (name) => page.getByRole('radio', { name, exact: true }).click();
    await fill('Gradient');
    await turns((p) => p[3] === 255 && p[0] > 230, 'a gradient is behind the subject');
    await shot('wall-gradient');
    await fill('Colour');
    await page.getByRole('textbox', { name: 'Background colour, code' }).fill('#141e3c');
    await turns((p) => p.join() === '20,30,60,255', 'the colour is behind the subject');
    await page.waitForTimeout(500);
    await shot('wall-colour');
    await page.getByRole('button', { name: 'Pick it from the picture' }).click();
    const sheet = await page.locator('.sheet canvas').boundingBox();
    // The strongest light on the wall is at the left; the preview shows the colour that was put there.
    await page.mouse.move(sheet.x + sheet.width * 0.03, sheet.y + sheet.height * 0.05);
    await page.getByText(/^#[0-9a-f]{6} at/).waitFor();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Pick a colour from the picture', pressed: true }).click();

    await page.getByRole('tab', { name: 'Export', exact: true }).click();
    await page.getByRole('radio', { name: 'PNG', exact: true }).click();
    const to = join(out, 'wall.png');
    await answer(to);
    await page.getByRole('button', { name: 'Save a copy' }).click({ timeout: 90000 });
    await until(() => existsSync(to), 'the picture is saved', 300);
    // Compared with the same drawing made without any wall.
    const said = execFileSync('python3', [
      '-I',
      '-c',
      `import sys
import numpy as np
from PIL import Image
a, b = (np.asarray(Image.open(p).convert('RGB')).astype(int) for p in sys.argv[1:])
d = np.abs(a - b); print(a.shape == b.shape, d.mean() < 1.5, (np.maximum(a[..., 0], a[..., 2]) + 20 < a[..., 1]).mean() < 0.001, round(float(d.mean()), 3), int(d.max()))`,
      to,
      join(fx, 'wall-true.png'),
    ]);
    console.log(`     wall: ${String(said).trim()}`);
    assert.match(String(said), /^True True True/);
  },

  async history({ page, answer, shot, out, home, tool, choose, press, saveAs }) {
    const past = page.locator('.past');
    const visit = () => page.getByRole('button', { name: 'History', exact: true }).click();
    await visit();
    await past.getByText('Nothing here yet').waitFor();
    await answer('survey.pdf');
    await past.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.getByRole('button', { name: /^Close survey/ }).click();
    await tool('PDF to Excel', /PDF to Excel/);
    const pdf = join(home, 'ledger.pdf');
    execFileSync('python3', [join(root, 'tests/fixtures/ledger.py'), pdf]);
    await choose(pdf);
    await press('Convert');
    await saveAs('ledger.xlsx');
    await visit();
    await past.getByRole('region', { name: 'Today' }).waitFor();
    // The list known from before shows first and is then read again.
    await until(async () => (await past.locator('li').count()) === 2, 'both files are listed');
    assert.deepEqual(await past.locator('li strong').allTextContents(), ['ledger.xlsx', 'survey.pdf']);
    await shot('history');
    await past.getByRole('radio', { name: 'Opened' }).click();
    await past.getByRole('button', { name: /^survey\.pdf/ }).click();
    await page.locator('.pages canvas').first().waitFor();
    await visit();
    await past.getByRole('button', { name: 'Remove ledger.xlsx from the history' }).click();
    await until(async () => (await past.locator('li').count()) === 1, 'one entry is left');
    await past.getByRole('button', { name: 'Clear history' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Clear history' }).click();
    await past.getByText('Nothing here yet').waitFor();
    assert.ok(existsSync(join(out, 'ledger.xlsx')), 'files stay when the list is cleared');
  },

  async document({ page, answer, shot, out }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.waitForTimeout(900);
    await shot('read');
    await mode('Edit');
    await page.getByRole('radio', { name: 'Lines' }).click();
    await page.getByRole('button', { name: /Edit text: Annual report/ }).click();
    await page.keyboard.type('Yearly report for the walking routes');
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: /Edit text: Yearly report/ }).waitFor();
    await shot('edit');
    await mode('Redact');
    await page.getByLabel('Text to remove').fill('01 555 0100');
    await page.getByRole('button', { name: 'Mark', exact: true }).click();
    await page.getByText('1 area marked').waitFor();
    await page.getByRole('button', { name: 'Remove marked content' }).click();
    await page.getByText('0 areas marked').waitFor({ timeout: 20000 });
    await mode('Pages');
    await page.waitForTimeout(700);
    await shot('pages');
    await answer(join(out, 'edited.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    for (let i = 0; i < 40 && !existsSync(join(out, 'edited.pdf')); i++) await page.waitForTimeout(100);
    const raw = readFileSync(join(out, 'edited.pdf'), 'latin1');
    assert.ok(!raw.includes('01 555 0100') && !/quirehut|sorwar/i.test(raw), 'the copy contains text it must not');
  },

  // What is on screen is in the saved file, or the person is asked: nothing is dropped or left in silently.
  async unfinished({ page, answer, shot, out, tool, view }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    const read = (f) => execFileSync('pdftotext', [f, '-']).toString();
    const save = async (name) => {
      await answer(join(out, name));
      await page.getByRole('button', { name: 'Save a copy' }).first().click();
    };
    const written = async (name) => {
      const f = join(out, name);
      // Removing content draws the pages again, which takes a busy machine longer than a plain save.
      await until(async () => existsSync(f), `${name} is written`, 600);
      await page.waitForTimeout(300);
      return read(f);
    };
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.waitForTimeout(900);

    // Typed text that was never added with the button.
    await mode('Edit');
    await page.locator('.strip').getByRole('button', { name: 'Add', exact: true }).click();
    await page.getByRole('button', { name: 'Text', exact: true }).last().click();
    await page.getByPlaceholder('Type here').fill('ZEBRA CROSSING NOTE');
    await page.waitForTimeout(900);
    const paper = await page.locator('.pages canvas').first().boundingBox();
    await page.mouse.click(paper.x + paper.width / 2, paper.y + 60);
    await until(() => page.getByRole('button', { name: 'Add to page' }).isEnabled(), 'the text has its place on the page');
    await save('typed.pdf');
    assert.match(await written('typed.pdf'), /ZEBRA CROSSING NOTE/);

    // A marked area is not silently left readable.
    await mode('Redact');
    await page.getByLabel('Text to remove').fill('01 555 0100');
    await page.getByRole('button', { name: 'Mark', exact: true }).click();
    await page.getByText('1 area marked').waitFor();
    await page.getByRole('button', { name: 'Save a copy' }).first().click();
    const asked = page.getByRole('dialog', { name: 'Marked content is not removed yet' });
    await asked.waitFor();
    await shot('ask-redaction');
    await asked.getByRole('button', { name: 'Cancel' }).click();
    await page.waitForTimeout(500);
    await page.getByText('1 area marked').waitFor();

    // Another tool is given the document only after the same question.
    await page.keyboard.press('ControlOrMeta+k');
    await page.keyboard.type('Compress PDF');
    await page.waitForTimeout(200);
    await page.keyboard.press('Enter');
    await asked.waitFor();
    await asked.getByRole('button', { name: 'Cancel' }).click();

    await save('removed.pdf');
    await asked.getByRole('button', { name: 'Remove, then continue' }).click();
    assert.ok(!(await written('removed.pdf')).includes('555 0100'), 'the number is gone');

    // Page numbers are plain numbers unless Bates numbers are asked for.
    await page.getByRole('button', { name: 'Close survey.pdf' }).click();
    await tool('Page numbers');
    await answer('survey.pdf');
    await view().getByRole('button', { name: /^Choose/ }).click();
    await view().getByRole('button', { name: 'Add numbers' }).click();
    await answer(join(out, 'numbered.pdf'));
    await view()
      .getByRole('button', { name: /^Save as/ })
      .click();
    const numbered = await written('numbered.pdf');
    assert.match(numbered, /(^|\n)2 ?\/ ?6/);
    assert.doesNotMatch(numbered, /000002/);
  },

  /** A screen picture and a recording, saved, then read back and marked. */
  async capture({ page, answer, tool, view, out, shot, crash }) {
    // A drawn screen stands in for the system's, so that its pixels are known. Everything after it is real.
    await page.evaluate(() => {
      // Two tones stand in for the computer's sound and the microphone.
      const tone = async (hertz) => {
        const sound = new AudioContext(),
          out = sound.createMediaStreamDestination(),
          source = new OscillatorNode(sound, { frequency: hertz });
        source.connect(out);
        source.start();
        await sound.resume();
        return out.stream.getAudioTracks()[0];
      };
      navigator.mediaDevices.getUserMedia = async () => new MediaStream([await tone(1000)]);
      let firstPicture = true;
      let refused = false;
      navigator.mediaDevices.getDisplayMedia = async (asked) => {
        if (!refused) {
          refused = true;
          throw new DOMException('No screen selected', 'NotAllowedError');
        }
        const c = Object.assign(document.createElement('canvas'), { width: 640, height: 360 });
        const g = c.getContext('2d');
        let turn = 0;
        const paint = () => {
          g.fillStyle = 'rgb(13, 92, 54)';
          g.fillRect(0, 0, 640, 360);
          g.fillStyle = 'rgb(255, 0, 0)';
          g.fillRect(240, 150, 160, 60);
          g.fillStyle = turn++ % 2 ? '#fff' : '#eee';
          g.fillRect(600, 320, 20, 20);
        };
        paint();
        if (firstPicture) {
          // A canvas stream may round the first red pixel to #FF0100 in YUV.
          // Feed exact RGBA pixels for the colour picker and lossless PNG checks.
          firstPicture = false;
          const track = new MediaStreamTrackGenerator({ kind: 'video' });
          const writer = track.writable.getWriter();
          const pixels = g.getImageData(0, 0, c.width, c.height).data;
          const timer = setInterval(async () => {
            if (track.readyState === 'ended') return clearInterval(timer);
            if (writer.desiredSize <= 0) return;
            const frame = new VideoFrame(pixels, {
              format: 'RGBA', codedWidth: c.width, codedHeight: c.height, timestamp: Math.round(performance.now() * 1000),
            });
            try {
              await writer.write(frame);
            } finally {
              frame.close();
            }
          }, 40);
          return new MediaStream([track]);
        }
        setInterval(paint, 40);
        const screen = c.captureStream(30);
        if (asked.audio) screen.addTrack(await tone(440));
        return screen;
      };
    });
    // Decoded by the browser, apart from the engine that wrote the file.
    const pixels = (file) =>
      page.evaluate(async (data) => {
        const image = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))]));
        const c = new OffscreenCanvas(image.width, image.height).getContext('2d');
        c.drawImage(image, 0, 0);
        const all = c.getImageData(0, 0, image.width, image.height).data;
        let red = 0;
        for (let i = 0; i < all.length; i += 4) if (all[i] > 180 && all[i + 1] < 80) red++;
        return { size: [image.width, image.height], red, corner: [...all.slice(0, 3)] };
      }, readFileSync(file).toString('base64'));

    await tool('Capture and record', 'Capture & Record');
    const takeScreen = view().getByTestId('take-picture');
    await takeScreen.focus();
    await page.keyboard.press('Enter');
    await view().getByRole('alert').filter({ hasText: 'Nothing was shared' }).waitFor();
    assert.equal(await takeScreen.isEnabled(), true);
    await takeScreen.click();
    await view().getByText('640 × 360 pixels').waitFor();
    await view().getByTestId('picture-frame').click();
    await view().getByText('#FF0000', { exact: true }).waitFor();
    await shot('capture-picture');
    await answer(join(out, 'screen.png'));
    await view().getByRole('button', { name: 'Save picture…' }).click();
    await until(() => existsSync(join(out, 'screen.png')), 'the saved picture', 100);
    assert.deepEqual(await pixels(join(out, 'screen.png')), { size: [640, 360], red: 160 * 60, corner: [13, 92, 54] });

    // An area of the picture is saved by itself: here it holds a quarter of the red.
    const drag = async (over, [x, y, w, h], [width, height]) => {
      const b = await over.boundingBox();
      await page.mouse.move(b.x + (x / width) * b.width, b.y + (y / height) * b.height);
      await page.mouse.down();
      await page.mouse.move(b.x + ((x + w) / width) * b.width, b.y + ((y + h) / height) * b.height, { steps: 4 });
      await page.mouse.up();
    };
    await view().getByRole('radio', { name: 'Area', exact: true }).click();
    await drag(view().locator('.frame .region'), [320, 160, 160, 90], [640, 360]);
    await view().getByText('160 × 90 pixels at 320, 160').waitFor();
    await shot('capture-area');
    await answer(join(out, 'area.png'));
    await view().getByRole('button', { name: 'Save area…' }).click();
    await until(() => existsSync(join(out, 'area.png')), 'the saved area', 300);
    assert.deepEqual(await pixels(join(out, 'area.png')), { size: [160, 90], red: 80 * 50, corner: [255, 0, 0] });

    // Covering the red part leaves none of it in the saved file.
    await view().getByRole('button', { name: 'Annotate or redact' }).click();
    await page.getByRole('button', { name: 'Add an area' }).click();
    await page.getByRole('button', { name: 'Use these settings on many images' }).click();
    const privacy = page.getByRole('dialog', { name: 'Hidden areas will be visible' });
    await privacy.getByRole('button', { name: 'Cancel' }).click();
    await privacy.waitFor({ state: 'hidden' });
    await page.getByRole('tab', { name: 'Export', exact: true }).click();
    await page.getByRole('radio', { name: 'PNG', exact: true }).click();
    await answer(join(out, 'covered.png'));
    await page.getByRole('button', { name: 'Save a copy' }).click({ timeout: 90000 });
    await until(() => existsSync(join(out, 'covered.png')), 'the covered picture', 300);
    assert.deepEqual(await pixels(join(out, 'covered.png')), { size: [640, 360], red: 0, corner: [13, 92, 54] });

    await tool('Capture and record', 'Capture & Record');
    await view().getByRole('radio', { name: 'Record video' }).click();
    const state = view().getByTestId('recording-state');
    await view().getByRole('button', { name: 'Start recording' }).click();
    await state.getByRole('status').filter({ hasText: /^Recording$/ }).waitFor();
    await state.getByRole('timer').waitFor();
    assert.equal(await state.getByRole('status').getByRole('timer').count(), 0);
    await page.waitForTimeout(2500);
    await view().getByRole('button', { name: 'Pause' }).click();
    await state.getByText('Paused').waitFor();
    await page.waitForTimeout(1500);
    await view().getByRole('button', { name: 'Resume' }).click();
    await page.waitForTimeout(1500);
    await shot('capture-recording');
    await view().getByRole('button', { name: 'Stop' }).click();
    await state.getByText('Recorded').waitFor();
    // It plays in the page, from the file that the application holds.
    const played = await view()
      .locator('video[aria-label="The recording"]')
      .evaluate(async (v) => {
        v.muted = true;
        await v.play();
        await new Promise((ok) => setTimeout(ok, 500));
        const c = new OffscreenCanvas(v.videoWidth, v.videoHeight).getContext('2d');
        c.drawImage(v, 0, 0);
        return { size: [v.videoWidth, v.videoHeight], at: v.currentTime, corner: [...c.getImageData(5, 5, 1, 1).data] };
      });
    assert.deepEqual(played.size, [640, 360]);
    assert.ok(played.at > 0 && Math.abs(played.corner[1] - 92) < 20, JSON.stringify(played));
    await answer(join(out, 'screen.mp4'));
    await view().getByRole('button', { name: 'Save recording…' }).click();
    await until(() => existsSync(join(out, 'screen.mp4')), 'the saved recording', 100);
    const film = readFileSync(join(out, 'screen.mp4'));
    assert.equal(film.toString('latin1', 4, 8), 'ftyp');
    await shot('capture-recorded');

    // Only the red area, with both sounds in one track.
    for (const name of ['Record only an area', 'Record computer sound', 'Record the microphone'])
      await view().getByRole('switch', { name }).click();
    await view().getByRole('button', { name: 'Start recording' }).click();
    await state.getByText('Choose the area to record.').waitFor();
    await drag(view().locator('.chooser .region'), [240, 150, 160, 60], [640, 360]);
    await shot('capture-choosing');
    await view().getByRole('button', { name: 'Record this area' }).click();
    await state.getByText('Recording', { exact: true }).waitFor();
    await view().getByText('Computer sound: being recorded · Microphone: on').waitFor();
    await page.waitForTimeout(3000);
    await view().getByRole('button', { name: 'Stop' }).click();
    await state.getByText('Recorded').waitFor();
    await answer(join(out, 'area.mp4'));
    await view().getByRole('button', { name: 'Save recording…' }).click();
    await until(() => existsSync(join(out, 'area.mp4')), 'the saved area recording', 100);
    const heard = await page.evaluate(async (data) => {
      const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
      // Frames are read from the page's own player, which shows the file the application holds.
      const player = document.querySelector('video[aria-label="The recording"]');
      player.muted = true;
      await player.play();
      await new Promise((ok) => setTimeout(ok, 500));
      const c = new OffscreenCanvas(player.videoWidth, player.videoHeight).getContext('2d');
      c.drawImage(player, 0, 0);
      const sound = await new OfflineAudioContext(1, 1, 48000).decodeAudioData(bytes.buffer);
      const all = sound.getChannelData(0).subarray(24000, 72000);
      // How loud one pitch is in one second of the decoded sound.
      const at = (hertz) => {
        const k = 2 * Math.cos((2 * Math.PI * hertz) / sound.sampleRate);
        let a = 0,
          b = 0;
        for (const v of all) [a, b] = [v + k * a - b, a];
        return Math.sqrt(a * a + b * b - k * a * b) / (all.length / 2);
      };
      return {
        size: [player.videoWidth, player.videoHeight],
        middle: [...c.getImageData(80, 30, 1, 1).data],
        computer: at(440),
        microphone: at(1000),
        neither: at(2500),
      };
    }, readFileSync(join(out, 'area.mp4')).toString('base64'));
    assert.deepEqual(heard.size, [160, 60]);
    assert.ok(heard.middle[0] > 180 && heard.middle[1] < 80, JSON.stringify(heard));
    assert.ok(heard.computer > 0.1 && heard.microphone > 0.1 && heard.neither < 0.02, JSON.stringify(heard));

    // Reopen a third, unsaved take after losing the working folder.
    await view().getByRole('switch', { name: 'Record only an area' }).click();
    await view().getByRole('button', { name: 'Start recording' }).click();
    await state.getByText('Recording', { exact: true }).waitFor();
    await page.waitForTimeout(1500);
    await view().getByRole('button', { name: 'Stop' }).click();
    await state.getByText('Recorded').waitFor();
    await crash();
    await tool('Capture and record', 'Capture & Record');
    const tray = view().getByTestId('recent-tray');
    if (!(await tray.isVisible())) await view().getByTestId('recent-toggle').click();
    const unsaved = tray.locator('.tray-item:has(.pill.unsaved, .pill.recoverable)');
    await unsaved.first().waitFor();
    assert.equal(await unsaved.count(), 1, 'saved recordings stay saved');
    await unsaved.getByRole('button', { name: 'Recover' }).click();
    const recovered = view().locator('video[aria-label="The recording"]');
    await recovered.waitFor();
    await until(async () => recovered.evaluate((v) => v.videoWidth === 640 && v.videoHeight === 360), 'recovered video decodes');
  },

  async edit({ page, answer, shot, out }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    const radio = (name) => page.getByRole('radio', { name, exact: true }).click();
    const panel = page.locator('.inspector');
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    // The tiles of the first page as one text, whatever order they were drawn in.
    const pixels = `[...document.querySelector('.pages canvas').parentElement.querySelectorAll('canvas')]
      .map((c) => c.style.cssText + c.toDataURL()).sort().join()`;
    await page.waitForTimeout(400);
    const seen = await page.evaluate(pixels);
    await mode('Edit');
    // A double-click on text starts typing at that place, and nothing on the page moves.
    await page.getByRole('button', { name: /^Text: Fern cover/ }).dblclick();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
    await typing.waitFor();
    await page.locator('.edit .caret').waitFor();
    await page.waitForTimeout(400);
    assert.ok((await page.evaluate(pixels)) === seen, 'the page looks the same while a paragraph is open');
    await page.keyboard.type('x');
    await until(async () => (await page.evaluate(pixels)) !== seen, 'typing shows on the page');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => (await page.evaluate(pixels)) === seen, 'undoing brings the exact page back');
    await page.keyboard.press('Escape');
    await typing.waitFor({ state: 'detached' });

    await radio('Type');
    await radio('Flexible');
    const para = page.getByRole('button', { name: /^Edit paragraph: Fern cover/ });
    const low = page.getByRole('button', { name: /^Edit paragraph: Contact the survey/ });
    const before = await low.boundingBox();
    await para.click();
    await typing.press('End');
    await typing.press('ControlOrMeta+End');
    assert.ok(await typing.evaluate((e) => e.selectionStart === e.value.length && e.selectionEnd === e.value.length));
    await page.keyboard.type(' Volunteers from three villages have offered to help with the work, and tools are ready.');
    await panel.getByRole('group', { name: 'Style' }).waitFor();
    await shot('edit-text');
    // Style two words found by selecting them.
    await page.keyboard.press('ControlOrMeta+Home');
    for (let i = 0; i < 10; i++) await page.keyboard.press('Shift+ArrowRight');
    await panel.getByRole('button', { name: 'Bold' }).click();
    await panel.getByRole('button', { name: 'Apply', exact: true }).click();
    const now = page.getByRole('button', { name: /^Edit paragraph: Fern cover grew.*tools are ready\.$/ });
    await now.waitFor();
    const after = await low.boundingBox();
    assert.ok(after.y > before.y + 10, 'the text below makes room');
    await now.click();
    await typing.press('ControlOrMeta+Home');
    assert.ok(await typing.evaluate((e) => e.selectionStart === 0 && e.selectionEnd === 0));
    await until(
      async () => (await panel.getByRole('button', { name: 'Bold' }).getAttribute('aria-pressed')) === 'true',
      'the bar shows that the text is bold',
    );
    await typing.press('Escape');
    await typing.waitFor({ state: 'detached' });
    await shot('edit-done');

    await radio('Select');
    const pic = page.getByRole('button', { name: 'Picture 1', exact: true });
    const was = await pic.boundingBox();
    await page.mouse.move(was.x + was.width / 2, was.y + was.height / 2);
    await page.mouse.down();
    await page.mouse.move(was.x + was.width / 2 + 30, was.y + was.height / 2 + 6, { steps: 4 });
    await page.mouse.up();
    await page.waitForFunction((x) => document.querySelector('.spot.picture')?.getBoundingClientRect().x > x + 20, was.x);
    await panel.getByRole('heading', { name: 'Picture' }).waitFor();
    await shot('arrange');
    await panel.getByRole('button', { name: 'Duplicate' }).click();
    await page.getByRole('button', { name: 'Picture 2', exact: true }).waitFor();
    await page.keyboard.press('Delete');
    await page.getByRole('button', { name: 'Picture 2', exact: true }).waitFor({ state: 'detached' });
    await page.getByRole('button', { name: /^Text: Summary/ }).click();
    await panel.getByRole('button', { name: 'Turn right' }).click();
    await page.waitForFunction(() => {
      const b = document.querySelector('.held')?.getBoundingClientRect();
      return b && b.height > b.width;
    });
    await page.getByRole('button', { name: 'Undo' }).click();
    await page.waitForFunction(() => {
      const e = document.querySelector('.spot.text[aria-label^="Text: Summary"]');
      return e && e.offsetWidth > e.offsetHeight;
    });
    await answer(join(out, 'edited.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    for (let i = 0; i < 40 && !existsSync(join(out, 'edited.pdf')); i++) await page.waitForTimeout(100);
    const said = execFileSync('pdftotext', ['-layout', join(out, 'edited.pdf'), '-']).toString();
    assert.match(
      said.replace(/\s+/g, ' '),
      /Fern cover grew on .* next season\. Volunteers from three villages .* ready\. Contact the survey/,
    );
  },

  /** A paragraph that outgrows its page says so, and goes on where somebody wants it to. */
  async onward({ page, answer, shot, out }) {
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.locator('.strip').getByRole('tab', { name: 'Edit', exact: true }).click();
    await page.locator('.inspector').getByRole('radio', { name: 'Type', exact: true }).click();
    const wheel = async (sel) => {
      for (let i = 0; i < 20 && !(await page.getByRole('button', { name: sel }).isVisible()); i++) {
        await page.mouse.move(640, 500);
        await page.mouse.wheel(0, 300);
        await page.waitForTimeout(150);
      }
    };
    await wheel(/^Edit paragraph: The same two people/);
    await page.getByRole('button', { name: /^Edit paragraph: The same two people/ }).click();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
    await typing.press('ControlOrMeta+End');
    assert.ok(await typing.evaluate((e) => e.selectionStart === e.value.length && e.selectionEnd === e.value.length));
    const more = Array.from(
      { length: 50 },
      (_, i) => ` Visit ${i + 1} found the gauge full and the path beside the old quarry dry.`,
    );
    await page.keyboard.insertText(more.join(''));
    const bar = page.getByRole('toolbar', { name: 'Text formatting' });
    await bar.getByText(/no room at the end of this page/).waitFor();
    await shot('onward-asks');
    await bar.getByRole('button', { name: 'Continue on page 3' }).click();
    await bar.getByText(/^\d+ lines? on page 3$/).waitFor();
    assert.match(await bar.getByLabel('Place on the next page').innerText(), /Above “Appendix 1”/);
    await shot('onward-place');
    // The next page shows the lines before anything is applied.
    await page.mouse.move(640, 500);
    await page.mouse.wheel(0, 420);
    await page.waitForTimeout(900);
    await shot('onward-preview');
    await page.keyboard.press('ControlOrMeta+Enter');
    await typing.waitFor({ state: 'detached' });
    await page.getByRole('button', { name: /^Edit paragraph: .*Visit 50 found/ }).waitFor();
    await answer(join(out, 'onward.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(join(out, 'onward.pdf')), 'the copy is saved');
    const read = (n) =>
      execFileSync('pdftotext', ['-f', n, '-l', n, join(out, 'onward.pdf'), '-'])
        .toString()
        .replace(/\s+/g, ' ');
    const both = read('2').trim() + ' ' + read('3');
    assert.ok(both.includes(more.join('').trim()), both);
    assert.match(read('3'), /Visit 50 found .* dry\. Appendix 1/);
    assert.match(read('4'), /^Appendix 2/);
  },

  /** Changes laid over the original, and still there after the application was killed. */
  async recovery({ page, answer, shot, crash }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    const compare = page.getByRole('button', { name: 'Compare with the original' });
    assert.ok(await compare.isDisabled(), 'nothing to compare yet');
    await mode('Edit');
    await page.getByRole('button', { name: /^Text: Annual report/ }).click();
    await page.keyboard.press('Delete');
    await page.getByRole('button', { name: /^Text: Annual report/ }).waitFor({ state: 'detached' });
    await mode('Read');
    await compare.click();
    const divider = page.getByRole('slider', { name: 'Original and edited' }).first();
    await page.locator('.was canvas').first().waitFor();
    await divider.focus();
    await page.keyboard.press('ArrowRight');
    assert.equal(await divider.getAttribute('aria-valuenow'), '52');
    await page.waitForTimeout(400);
    await shot('compare');
    // The two sides show the page before and after: the deleted line is there on one side only.
    const dark = (before) =>
      page.evaluate((b) => {
        const first = document.querySelector('.pages .page');
        let n = 0;
        for (const c of first.querySelectorAll('canvas')) {
          if (!!c.closest('.was') !== b) continue;
          const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
          for (let i = 0; i < d.length; i += 4) if (d[i] < 160 && d[i + 1] < 160) n++;
        }
        return n;
      }, before);
    await until(async () => (await dark(true)) > (await dark(false)) + 50, 'the original has more on it');
    await page.keyboard.press('Escape');
    await divider.waitFor({ state: 'detached' });

    await crash();
    await page.getByRole('heading', { name: 'Changes that weren’t saved' }).waitFor();
    await shot('recovery');
    await page.getByRole('button', { name: 'Open survey.pdf with its changes' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.getByText('Unsaved changes', { exact: true }).waitFor();
    await mode('Edit');
    await page.getByRole('button', { name: /^Text: Valley Survey/ }).waitFor();
    assert.equal(await page.getByRole('button', { name: /^Text: Annual report/ }).count(), 0);
    await page.getByRole('button', { name: 'Undo' }).click();
    await page.getByRole('button', { name: /^Text: Annual report/ }).waitFor();
    // With everything undone nothing is kept.
    await crash();
    await page.waitForTimeout(300);
    assert.equal(await page.getByRole('heading', { name: 'Changes that weren’t saved' }).count(), 0);
  },

  /** Columns edited as one text. */
  async rebuild({ page, answer, shot, out }) {
    await answer('scans.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.strip').getByRole('tab', { name: 'Edit', exact: true }).click();
    await page.getByRole('button', { name: 'Turn into editable text…' }).click();
    await page.getByRole('button', { name: 'Find text' }).click();
    const parts = page.getByRole('button', { name: /^Scanned text/ });
    await parts.first().waitFor({ timeout: 60000 });
    await shot('rebuild-found');
    const before = await parts.count();
    assert.ok(before > 1);
    await parts.first().click();
    const words = page.getByLabel('Text to write');
    const typed = (await words.inputValue()).replace(/\S+$/, 'Rebuilt');
    await words.fill(typed);
    await shot('rebuild-chosen');
    await page.getByRole('button', { name: 'Make editable' }).click();
    await page.waitForFunction((n) => document.querySelectorAll('.spot.found').length === n - 1, before, { timeout: 30000 });
    await page.getByRole('button', { name: 'Done' }).click();
    // Now it is ordinary text of the page.
    await page
      .getByRole('button', { name: /^Edit paragraph: .*Rebuilt/ })
      .first()
      .click();
    await page.getByRole('textbox', { name: /^Paragraph text/ }).waitFor();
    await page.keyboard.press('Escape');
    await shot('rebuild-done');
    const to = join(out, 'rebuilt.pdf');
    await answer(to);
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(to), 'the copy is saved');
    const text = execFileSync('pdftotext', ['-l', '1', to, '-']).toString();
    assert.match(text, /Rebuilt/);
  },

  async columns({ page, answer, shot, out }) {
    await answer(join(root, 'crates/pdf/tests/made/columns.pdf'));
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.locator('.strip').getByRole('tab', { name: 'Edit', exact: true }).click();
    const text = (start) => page.getByRole('button', { name: new RegExp(`^Text: ${start}`) });
    // Chosen in any order; they are read by column.
    await text('northern').click();
    await text('The valley').click({ modifiers: ['Shift'] });
    await text('full data').click({ modifiers: ['Shift'] });
    await page.getByRole('button', { name: 'Edit as one text' }).click();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
    await typing.waitFor();
    await page.locator('.edit .sel').first().waitFor();
    await typing.press('ControlOrMeta+Home');
    assert.ok(await typing.evaluate((e) => e.selectionStart === 0 && e.selectionEnd === 0));
    await page.keyboard.type('After a long and rather wet winter, the surveyors returned. ');
    await page.waitForTimeout(700);
    await shot('columns');
    await page.locator('.inspector').getByRole('button', { name: 'Apply', exact: true }).click();
    await typing.waitFor({ state: 'detached' });
    await text('After a long').waitFor();
    await answer(join(out, 'columns.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(join(out, 'columns.pdf')), 'the copy is saved');
    const words = execFileSync('pdftotext', ['-raw', join(out, 'columns.pdf'), '-'])
      .toString()
      .replace(/\s+/g, ' ');
    assert.ok(words.includes('surveyors returned. The valley survey covered') && words.includes('read at the office.'), words);
  },

  async objects({ page, answer, shot, out, told }) {
    const panel = page.locator('.inspector');
    // Nothing stands anywhere while a page is being read again.
    const place = async (l) => (await l.boundingBox()) ?? { x: NaN, y: NaN, width: NaN, height: NaN };
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.locator('.strip').getByRole('tab', { name: 'Edit', exact: true }).click();
    const pic = page.getByRole('button', { name: 'Picture 1', exact: true });
    const title = page.getByRole('button', { name: /^Text: / }).first();
    await pic.waitFor();

    // One thing lines up with the page.
    await pic.click();
    await panel.getByRole('button', { name: 'Align left edges' }).click();
    const edge = await page.locator('.pages .layer').first().boundingBox();
    await until(async () => Math.abs((await place(pic)).x - edge.x) < 1.5, 'the picture stands at the left edge');

    // Two things move as one once they are grouped, and undoing keeps them together.
    await title.click({ modifiers: ['Shift'] });
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    await panel.getByRole('button', { name: 'Group', exact: true }).click();
    await page.keyboard.press('Escape');
    await title.click();
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    const before = [await place(pic), await place(title)];
    // Quickly after each other, because a pause makes two steps of it.
    await page.locator('.held').evaluate(async (e) => {
      const key = { key: 'ArrowDown', shiftKey: true, bubbles: true, cancelable: true };
      for (let i = 0; i < 6; i++) {
        e.dispatchEvent(new KeyboardEvent('keydown', key));
        await new Promise((r) => setTimeout(r));
      }
    });
    await until(async () => (await place(pic)).y > before[0].y + 20, 'the group moves');
    const moved = [await place(pic), await place(title)];
    assert.ok(Math.abs(moved[0].y - before[0].y - (moved[1].y - before[1].y)) < 1.5, 'both by the same distance');
    await page.getByRole('button', { name: 'Undo' }).click();
    await until(async () => Math.abs((await place(pic)).y - before[0].y) < 1, 'undone');
    // Undoing at once takes back the move itself, not the step before it.
    await title.click();
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    await page.locator('.held').press('Shift+ArrowDown');
    await page.keyboard.press('ControlOrMeta+z');
    await page.waitForTimeout(1200);
    assert.ok(Math.abs((await place(pic)).y - before[0].y) < 1, 'the move came back after it was undone');
    assert.ok(Math.abs((await place(pic)).x - before[0].x) < 1, 'an earlier step was undone instead');
    await title.click();
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    await panel.getByRole('button', { name: 'Ungroup' }).click();
    await page.keyboard.press('Escape');

    // Dragging near something shows a guide and lands exactly on it.
    const goal = await place(title),
      from = await place(pic);
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(from.x + from.width / 2 + goal.x - from.x + 3, from.y + from.height / 2 + 9, { steps: 5 });
    await page.locator('.guide.x').waitFor();
    await shot('snapping');
    await page.mouse.up();
    await until(async () => Math.abs((await place(pic)).x - goal.x) < 1, 'the picture lines up with the text');

    // Locked things stay.
    await panel.getByRole('button', { name: 'Lock', exact: true }).click();
    const fixed = await place(pic);
    await page.mouse.move(fixed.x + 30, fixed.y + 30);
    await page.mouse.down();
    await page.mouse.move(fixed.x + 90, fixed.y + 60, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.press('Delete');
    await page.waitForTimeout(400);
    assert.deepEqual(await place(pic), fixed);
    await panel.getByRole('button', { name: 'Unlock' }).click();

    // A guide from the ruler, then a crop that can be taken back.
    await panel.getByRole('button', { name: 'Rulers' }).click();
    const ruler = await page.locator('.ruler.y').first().boundingBox();
    await page.mouse.move(ruler.x + 8, ruler.y + 200);
    await page.mouse.down();
    await page.mouse.move(ruler.x + 120, ruler.y + 200, { steps: 3 });
    await page.mouse.up();
    await page.getByRole('separator', { name: /^Guide at/ }).waitFor();
    await shot('rulers');
    await panel.getByRole('button', { name: 'Crop…' }).click();
    const corner = page.getByRole('group', { name: /^Visible part/ }).getByRole('button', { name: /^bottom right/i });
    const c = await corner.boundingBox();
    await page.mouse.move(c.x + c.width / 2, c.y + c.height / 2);
    await page.mouse.down();
    await page.mouse.move(c.x + c.width / 2 - fixed.width / 2, c.y + c.height / 2 - fixed.height / 2, { steps: 4 });
    await page.mouse.up();
    await shot('crop');
    await panel.getByRole('button', { name: 'Crop', exact: true }).click();
    await until(async () => Math.abs((await place(pic)).width - fixed.width / 2) < 3, 'half of the picture shows');
    await pic.click();
    await panel.getByRole('button', { name: 'Show all of it' }).click();
    await until(async () => Math.abs((await place(pic)).width - fixed.width) < 1.5, 'all of it shows again');

    // Every match is listed first; what is unticked stays.
    await panel.getByRole('button', { name: 'Find and replace…' }).click();
    await panel.getByLabel('Find', { exact: true }).fill('survey');
    await panel.getByLabel('Replace with').fill('Moss');
    await panel.getByRole('button', { name: 'List matches' }).click();
    const said = panel.getByText(/\d+ match(es)?\. \d+ will be replaced/);
    await said.waitFor();
    const n = Number((await said.textContent()).match(/\d+/)[0]);
    assert.ok(n > 1, 'several matches');
    await panel.getByRole('checkbox', { name: /^Replace match 1 / }).uncheck();
    await shot('replace');
    await Promise.all([
      told(new RegExp(`${n - 1} match(es)? replaced`)),
      panel.getByRole('button', { name: `Replace ${n - 1}`, exact: true }).click(),
    ]);
    await answer(join(out, 'objects.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(join(out, 'objects.pdf')), 'saved');
    const text = execFileSync('pdftotext', [join(out, 'objects.pdf'), '-']).toString();
    assert.equal(text.match(/Moss/g)?.length, n - 1);
    assert.equal(text.match(/survey/gi)?.length, 1);
  },
  async trust({ page, tool, choose, answer, view, press, saveAs, shot, out, home, told }) {
    certificate(home);
    await tool('Sign with a certificate');
    await choose('survey.pdf');
    // A confirmation counts for the document that is there, so it waits for this one.
    await view().getByText('Choose the certificate file').waitFor();
    await answer(join(home, 'ada.p12'));
    await press('Choose…');
    await view().getByLabel('Certificate password').fill('synthetic');
    assert.ok(await view().getByRole('button', { name: 'Sign', exact: true }).isDisabled(), 'signing waits for the confirmation');
    await view()
      .getByLabel(/I have checked this version/)
      .check();
    await press('Sign');
    const signed = await saveAs('signed.pdf');
    await tool('Check document');
    await choose(signed);
    await press('Check every page');
    await view().getByText('Unchanged since signing').waitFor();
    await view().getByText('No. It leads to a certificate you haven’t chosen to trust').waitFor();
    await answer(join(home, 'c.pem'));
    await press('Add a certificate file…');
    await view().getByText('Yes, through a certificate you trust').waitFor();
    await shot('check');
    await tool('Split');
    await choose('survey.pdf');
    await press('Split');
    await view().getByText('Ready to save').waitFor();
    await answer(join(out, 'pages.zip'));
    await Promise.all([told('ZIP file saved'), press('Save as one ZIP file…')]);
    assert.deepEqual(readdirSync(out).sort(), ['pages.zip', 'signed.pdf']);
  },

  /** Whoever stops signing at any point has the document as it was, no new file, and no message about a failure. */
  async signing({ tool, choose, answer, view, press, saveAs, shot, out, home, notices, refused }) {
    certificate(home);
    const deed = join(home, 'deed.pdf');
    heavyDocument(deed);
    const before = digest(deed);
    const untouched = (when) => {
      assert.equal(digest(deed), before, `${when}: the document is as it was`);
      assert.deepEqual(readdirSync(out), [], `${when}: nothing was written`);
      assert.deepEqual([notices, refused], [[], []], `${when}: no message and no refusal`);
    };
    const sign = view().getByRole('button', { name: 'Sign', exact: true });
    await tool('Sign with a certificate');
    await choose(deed);
    await view().getByText('Choose the certificate file').waitFor();

    // The dialog for the certificate is closed without a choice.
    await answer();
    await press('Choose…');
    await view()
      .getByLabel(/I have checked this version/)
      .check();
    await view().getByText('Choose the certificate file').waitFor();
    assert.ok(await sign.isDisabled(), 'without a certificate there is nothing to sign with');
    untouched('certificate dialog');

    // The work itself is stopped.
    await answer(join(home, 'ada.p12'));
    await press('Choose…');
    await view().getByRole('button', { name: 'ada.p12' }).waitFor();
    await view().getByLabel('Certificate password').fill('synthetic');
    await sign.click();
    await press('Cancel');
    await view().getByText('Cancelled. Nothing else was saved.').waitFor();
    await shot('signing-stopped');
    assert.equal(await view().getByRole('alert').count(), 0, 'stopping is not shown as a failure');
    assert.equal(await view().getByRole('button', { name: 'Save as…' }).count(), 0, 'there is no result to save');
    untouched('stopped');

    // The same settings sign the document afterwards. The password was not kept.
    await press('Back to settings');
    assert.equal(await view().getByLabel('Certificate password').inputValue(), '');
    await view().getByLabel('Certificate password').fill('synthetic');
    await sign.click();
    await view().getByText('Ready to save').waitFor({ timeout: 60000 });

    // The dialog for the place is closed without a choice, and the result still waits.
    await answer();
    await press('Save as…');
    await until(() => view().getByRole('button', { name: 'Save as…' }).isEnabled(), 'the dialog was closed');
    await view().getByText('Ready to save').waitFor();
    untouched('place dialog');

    const signed = await saveAs('signed.pdf');
    assert.equal(digest(deed), before);
    assert.deepEqual(readdirSync(out), ['signed.pdf']);
    assert.match(readFileSync(signed).subarray(-200000).toString('latin1'), /\/ByteRange/);
  },

  async convert({ tool, choose, view, press, saveAs, shot, page }) {
    await tool('Remove background');
    await choose('portrait.jpg');
    await press('Remove background');
    await view().getByText('Ready to save').waitFor({ timeout: 60000 });
    await page.waitForTimeout(600);
    await shot('cutout');
    await tool('Contact sheet');
    await choose('hills.jpg', 'portrait.jpg', 'valley.png');
    await press('Create contact sheet');
    assert.ok(readFileSync(await saveAs('sheet.pdf'), 'latin1').startsWith('%PDF-'));
    await tool('Key sentences');
    await choose('survey.pdf');
    await press('Find key sentences');
    assert.match(readFileSync(await saveAs('key.md'), 'utf8'), /\(page \d+\)/);
    await tool('Page labels');
    await choose('survey.pdf');
    await press('Set labels');
    await saveAs('labels.pdf');
  },

  /** A photographed page is found, corrected by hand, cleaned and drawn on; then many go into one PDF. */
  async scan({ page, tool, choose, answer, view, press, out, saveAs, shot, fx }) {
    const before = digest(join(fx, 'page-photo.jpg'));
    await answer('page-photo.jpg');
    await tool('Straighten a page photo', 'Scan clean-up', 2);
    await press('Straighten the page');
    const corner = page.getByRole('button', { name: 'Top left corner' });
    await corner.waitFor();
    assert.equal(await page.getByText('No clear page edge was found').count(), 0, 'the sheet is recognised');
    await corner.focus();
    await page.keyboard.press('ArrowRight');
    await shot('corners');
    await press('Show the result');
    await view().getByRole('radio', { name: 'Colour' }).click();
    await page.waitForTimeout(700);
    await shot('scan');
    await page.getByRole('tab', { name: 'Rotate' }).click();
    await view().getByRole('button', { name: 'Right' }).click();
    await page.getByRole('tab', { name: 'Annotate' }).click();
    await view().getByRole('radio', { name: 'Shapes' }).click();
    await view().getByRole('radio', { name: 'Circle' }).click();
    const box = await view().locator('.marks').boundingBox();
    await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.3);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.5, { steps: 4 });
    await page.mouse.up();
    await view().getByRole('button', { name: 'Remove selected shape' }).waitFor();
    await page.waitForTimeout(700);
    await shot('shapes');
    await answer(join(out, 'flat.jpg'));
    await press('Save a copy');
    for (let i = 0; i < 60 && !existsSync(join(out, 'flat.jpg')); i++) await page.waitForTimeout(100);
    assert.ok(existsSync(join(out, 'flat.jpg')));
    assert.equal(digest(join(fx, 'page-photo.jpg')), before);
    // Carry the saved edits, never the unedited original. Then choose a different pair.
    await tool('Images to PDF');
    await view().getByRole('button', { name: 'Remove flat.jpg' }).waitFor();
    assert.equal(await view().getByRole('button', { name: 'Remove page-photo.jpg' }).count(), 0);
    await view().getByRole('button', { name: 'Remove flat.jpg' }).click();
    await choose('page-photo.jpg', 'fax.tif');
    await view()
      .getByRole('switch', { name: /Straighten photographed pages/ })
      .click();
    await press('Create PDF');
    await saveAs('scans.pdf');
    await answer(join(out, 'scans.pdf'));
    await page.getByRole('button', { name: 'Home', exact: true }).click();
    await page.keyboard.press('ControlOrMeta+o');
    await view().getByText('of 4', { exact: true }).waitFor({ timeout: 30000 });
    await view().getByRole('button', { name: 'Two pages' }).click();
    await page.waitForTimeout(500);
    await shot('facing');
    await view().getByRole('button', { name: 'Full screen' }).click();
    const full = page.getByRole('dialog', { name: 'Full screen' });
    await full.getByText('1 of 4').waitFor();
    await page.keyboard.press('ArrowRight');
    await full.getByText('2 of 4').waitFor();
    await page.keyboard.press('End');
    await full.getByText('4 of 4').waitFor();
    await page.keyboard.press('Escape');
    await full.waitFor({ state: 'detached' });
  },

  /** Answers leave as a spreadsheet and come back as one finished form per row. */
  async forms({ tool, choose, answer, view, press, saveAs, shot, page, out, home, told }) {
    await tool('Form data to a file');
    await choose('form.pdf');
    await press('Save data');
    const csv = readFileSync(await saveAs('form.csv'), 'utf8');
    const heads = csv.replace('\uFEFF', '').split('\r\n')[0].split(',');
    assert.ok(heads.includes('name') && heads.includes('news'), csv);
    writeFileSync(join(home, 'people.csv'), 'name,news\nAna Ñandú,true\n"Bo, Li",false\n');
    await tool('Fill many copies of a form');
    await choose('form.pdf');
    await answer(join(home, 'people.csv'));
    await press('Choose…');
    // The columns, their fields and the file names show before anything is made.
    await view().getByRole('heading', { name: '2 rows, 2 copies' }).waitFor();
    assert.equal(await view().getByLabel('Field for news').inputValue(), 'news');
    await view().getByLabel('Name files after this column').fill('name');
    await view()
      .getByText(/Ana Ñandú, Bo, Li/)
      .waitFor();
    await shot('forms-plan');
    await press('Fill forms');
    await view().getByText('Ready to save').waitFor();
    await shot('forms');
    await answer(join(out, 'all.zip'));
    await Promise.all([told('ZIP file saved'), press('Save as one ZIP file…')]);
    assert.ok(readFileSync(join(out, 'all.zip')).includes('form-filled-Ana Ñandú.pdf'));
    // Reloading would lose everything that is not saved.
    await page.evaluate(() => (window.kept = true));
    await page.keyboard.press('ControlOrMeta+r');
    await page.keyboard.press('F5');
    await page.waitForTimeout(300);
    assert.ok(await page.evaluate(() => window.kept), 'the window was reloaded');
  },

  /** A form is suggested, changed, ordered and made, and its sum works without a script. */
  async build({ tool, choose, answer, view, press, saveAs, shot, home }) {
    const text = 'Order form\n\nFull name: ______________________\n\nPrice: ______________\n\nPostage: ______________\n';
    writeFileSync(join(home, 'order.txt'), text);
    await tool('Documents to PDF');
    await choose(join(home, 'order.txt'));
    await press('Convert to PDF');
    const order = await saveAs('order.pdf');
    await tool('Build a form');
    await choose(order);
    await press('Suggest fields on this page');
    await view()
      .getByRole('button', { name: /^full-name/ })
      .waitFor();
    for (const n of ['price', 'postage']) {
      await view()
        .getByRole('button', { name: new RegExp(`^${n}`) })
        .click();
      await view().getByRole('switch', { name: 'Numbers only' }).click();
    }
    await press('Add field');
    await view().getByLabel('Name', { exact: true }).fill('total');
    await view().getByLabel('Help text').fill('Price and postage together');
    await view().getByRole('switch', { name: 'Numbers only' }).click();
    await view().getByLabel('Calculate', { exact: true }).selectOption('sum');
    for (const n of ['price', 'postage']) await view().getByLabel(n, { exact: true }).check();
    await press('Move total up');
    await shot('build');
    await press('Make the form');
    const made = await saveAs('made.pdf');
    writeFileSync(join(home, 'one.csv'), 'full-name,price,postage\nAna,10.5,2\n');
    await tool('Fill many copies of a form');
    await choose(made);
    await answer(join(home, 'one.csv'));
    await press('Choose…');
    await view().getByRole('heading', { name: '1 row, 1 copy' }).waitFor();
    await view().getByRole('switch', { name: 'Lock the answers' }).click();
    await press('Fill forms');
    const filled = execFileSync('pdftotext', ['-layout', await saveAs('order-ana.pdf'), '-']).toString();
    assert.ok(filled.includes('Ana') && filled.includes('12.50'), filled);
  },

  /** What a file hides is shown, removed and looked for again. Marked places are gone for good. */
  async share({ page, tool, choose, view, press, saveAs, shot }) {
    await tool('Clean before sharing');
    await choose('survey.pdf');
    await view()
      .getByRole('heading', { name: /hidden content found|Nothing hidden/ })
      .waitFor();
    await shot('clean');
    await press('Make a clean copy');
    await view()
      .getByText(/Nothing hidden was found|Cleaned, with something left/)
      .last()
      .waitFor({ timeout: 60000 });
    await shot('cleaned');
    await tool('Find and redact');
    await choose('survey.pdf');
    await view().getByLabel('Words and patterns').fill('01 555 ####');
    await press('Find places');
    await view()
      .getByRole('heading', { name: /places? chosen/ })
      .waitFor();
    assert.ok(await view().getByText('01 555 0100').first().isVisible());
    await view().getByRole('switch', { name: 'Same place on several pages' }).click();
    await view().getByLabel('Place to remove').waitFor();
    await page.waitForTimeout(700);
    await shot('find-redact');
    await press('Redact');
    const f = await saveAs('redacted.pdf');
    assert.equal(execFileSync('pdftotext', [f, '-']).toString().trim(), '');
    assert.ok(!readFileSync(f, 'latin1').includes('01 555 0100'));
  },

  async batch({ page, answer, shot, out, tool, choose, press }) {
    await page.getByRole('button', { name: 'Batch', exact: true }).click();
    await answer('hills.jpg', 'valley.png', 'tall.webp', 'portrait.jpg', 'broken.jpg', 'mark.png');
    await page.getByRole('button', { name: 'Choose files' }).click();
    await page.waitForTimeout(800);
    await page.getByRole('combobox', { name: 'Size' }).selectOption('longest');
    await answer(out);
    await page.getByRole('button', { name: 'Run on 6 files' }).click();
    await page.getByText('5 done, 1 failed').waitFor({ timeout: 30000 });
    await shot('batch');
    assert.equal(readdirSync(out).length, 5);

    // Documents with files beside them, and the same steps as a recipe, which names no files.
    const notes = join(out, 'notes'),
      made = join(out, 'made'),
      side = page.getByRole('complementary');
    mkdirSync(notes);
    mkdirSync(made);
    writeFileSync(join(notes, 'one.md'), '# One\n\n![Hills](hills.jpg)\n');
    writeFileSync(
      join(notes, 'two.md'),
      '# Two\n\n```vega-lite\n{"data":{"url":"sums.csv"},"mark":"bar","encoding":{"x":{"field":"fruit","type":"nominal"},"y":{"field":"n","type":"quantitative"}}}\n```\n',
    );
    writeFileSync(join(notes, 'sums.csv'), 'fruit,n\nCherry,3\nPlum,5\n');
    await page.getByRole('button', { name: 'New batch' }).click();
    await page.getByRole('button', { name: 'Clear', exact: true }).click();
    await page.getByRole('combobox', { name: 'What to do' }).selectOption({ label: 'Markdown to PDF' });
    await answer(join(notes, 'one.md'), join(notes, 'two.md'));
    await page.getByRole('button', { name: 'Choose files', exact: true }).click();
    // The documents must be in before the next dialog is answered, or the two can change places.
    await page.getByRole('button', { name: 'Run on 2 files' }).waitFor();
    await answer('hills.jpg', join(notes, 'sums.csv'));
    await side.getByRole('button', { name: 'Choose files…' }).click();
    const listed = (when) =>
      side
        .getByText('sums.csv')
        .waitFor()
        .catch(async () => assert.fail(`${when}, the side shows: ${await side.innerText()}`));
    await listed('after choosing them');
    await answer(made);
    await side.getByRole('button', { name: out.split('/').at(-1), exact: true }).click();
    await shot('batch-beside');
    const good = async (n) => {
      await page.getByRole('button', { name: 'Run on 2 files' }).click();
      // Results that are still being written have another name.
      const done = () => readdirSync(made).filter((f) => f.endsWith('.pdf'));
      await until(() => done().length === n, `${n} documents`, 60000);
      const all = done().map((f) => join(made, f));
      const count = (f) => all.filter(f).length;
      assert.equal(count((f) => /jpeg/.test(execFileSync('pdfimages', ['-list', f]).toString())), n / 2, 'the picture is there');
      assert.equal(count((f) => /Cherry[^]*Plum/.test(execFileSync('pdftotext', ['-layout', f, '-']).toString())), n / 2);
    };
    await good(2);
    await side.getByRole('button', { name: 'Save as recipe' }).click();
    await page.getByRole('dialog').getByRole('textbox').fill('Notes');
    await page.getByRole('dialog').getByRole('button', { name: 'Save', exact: true }).click();
    await until(async () => /Recipe: Notes/.test(await side.getByRole('combobox', { name: 'What to do' }).innerText()), 'saved');
    await listed('after saving the recipe');
    await page.getByRole('button', { name: 'New batch' }).click();
    await good(4);
    await tool('Compare documents');
    await choose('survey.pdf', 'survey-revised.pdf');
    await press('Compare');
    await page.getByText('pages changed').waitFor();
    await page.waitForTimeout(900);
    await shot('compare');
  },

  /** Copies a folder with every copy compared, then moves it, survives a crash, and orders the queue by hand. */
  async transfer({ page, answer, shot, home, out, tool, post, crash }) {
    const card = join(home, 'card'),
      side = page.getByRole('complementary', { name: 'Settings' });
    mkdirSync(join(card, 'trip'), { recursive: true });
    for (let i = 0; i < 12; i++) writeFileSync(join(card, 'trip', `photo ${i}.raw`), Buffer.alloc(200_000 + i, i));
    symlinkSync('/etc', join(card, 'elsewhere'));
    const from = async () => {
      await answer(card);
      await page.getByRole('button', { name: 'Choose a folder or drive' }).click();
    };
    await tool('Copy files safely');
    await from();
    await answer(out);
    await page.getByRole('button', { name: 'Choose the destination' }).click();
    await page.getByText('12 files, 2.4 MB.').waitFor();
    await page.getByText('1 entry left out').click();
    await page.getByText('Link to another place').waitFor();
    await shot('transfer-plan');
    await page.getByRole('button', { name: 'Copy 12 files' }).click();
    await side.getByRole('heading', { name: 'Finished' }).waitFor();
    await side.getByText('12 files compared and complete, 1 left out.').waitFor();
    assert.equal(readdirSync(join(card, 'trip')).length, 12, 'the originals stay');
    assert.deepEqual(readFileSync(join(out, 'card/trip/photo 7.raw')), readFileSync(join(card, 'trip/photo 7.raw')));
    await page.getByRole('cell', { name: 'trip/photo 7.raw' }).waitFor();
    await shot('transfer');
    const list = join(home, 'list.csv');
    await answer(list);
    await side.getByRole('button', { name: 'Save' }).click();
    await until(() => existsSync(list), 'the list is saved');
    assert.ok(!readFileSync(list, 'utf8').includes(home), 'the list names no place');

    await side.getByRole('button', { name: 'Copy something else' }).click();
    await from();
    await page.getByText('12 files seem to be there already').waitFor();
    // Replacement consent is for the reviewed files only, including changes of the same size.
    const target = join(out, 'card/trip/photo 3.raw');
    writeFileSync(target, 'before');
    const policy = side.getByRole('combobox', { name: 'When a name is taken' });
    await policy.selectOption('replace');
    const consent = side.getByRole('checkbox', { name: /Replace the listed files/ });
    const copy = side.getByRole('button', { name: 'Copy 12 files' });
    await consent.waitFor();
    await page.getByRole('list', { name: 'Files at the destination' }).getByText(/photo 3[.]raw/).waitFor();
    assert.ok(await copy.isDisabled(), 'replacement requires explicit consent');
    await consent.check();
    await policy.selectOption('skip');
    await consent.waitFor({ state: 'hidden' });
    await policy.selectOption('replace');
    await consent.waitFor();
    assert.ok(!(await consent.isChecked()), 'switching policies invalidates consent');
    await consent.check();
    writeFileSync(target, 'after!');
    await copy.click();
    await until(async () => (await consent.isVisible()) && !(await consent.isChecked()), 'changed destination needs another review');
    assert.equal(readFileSync(target, 'utf8'), 'after!');
    assert.ok(await copy.isDisabled());
    await consent.check();
    await copy.click();
    await side.getByRole('heading', { name: 'Finished' }).waitFor();
    assert.deepEqual(readFileSync(target), readFileSync(join(card, 'trip/photo 3.raw')));
    await side.getByRole('button', { name: 'Copy something else' }).click();
    await policy.selectOption('number');
    await from();
    await page.getByText('12 files seem to be there already').waitFor();
    writeFileSync(join(out, 'card/trip/photo 3.raw'), 'something else');
    await side.getByRole('switch', { name: /Move instead of copy/ }).click();
    await side.getByText('Originals are deleted for good').waitFor();
    await shot('transfer-move');
    await side.getByRole('button', { name: 'Move 12 files' }).click();
    await side.getByRole('heading', { name: 'Finished' }).waitFor();
    // Only the file whose copy this transfer made and read back has gone.
    assert.equal(readdirSync(join(card, 'trip')).length, 11);
    assert.equal(readFileSync(join(out, 'card/trip/photo 3.raw'), 'utf8'), 'something else');
    await page.getByRole('cell', { name: 'Moved as photo 3 (2).raw' }).waitFor();

    // A crash in the middle: the rest is offered on Home.
    const many = join(home, 'many');
    mkdirSync(many);
    for (let i = 0; i < 40; i++) writeFileSync(join(many, `${i}.bin`), Buffer.alloc(8_000_000, i));
    const ask = async (command) => post('/call', command);
    await answer(many);
    const a = await ask({ do: 'pickTransfer', folder: true });
    await answer(out);
    const b = await ask({ do: 'pickFolder' });
    const id = await ask({ do: 'startTransfer', request: { from: a.grant, to: b.grant } });
    await until(async () => (await ask({ do: 'transfers' })).find((t) => t.id === id).done > 2, 'some files are copied', 400);
    await ask({ do: 'pauseTransfer', id, on: true });
    await page.getByRole('button', { name: /^Batch/ }).click();
    const running = page.getByRole('region', { name: 'What’s running' });
    await running
      .getByText(/^Paused/)
      .first()
      .waitFor();
    await shot('jobs-transfer');
    await crash();
    await page.getByRole('heading', { name: 'Work that was interrupted' }).waitFor();
    await shot('interrupted');
    await page.getByRole('button', { name: 'Go on with the transfer of many' }).click();
    await side.getByRole('heading', { name: 'Finished' }).waitFor({ timeout: 60000 });
    assert.equal(readdirSync(join(out, 'many')).length, 40, 'whole files and nothing else');
  },

  /** Order, pause and cancel in the list of jobs, and where temporary files go. */
  async jobs({ page, answer, shot, home, out, fx, post }) {
    const ask = async (command) => post('/call', command);
    const batch = async (name) => {
      const d = join(home, name);
      mkdirSync(d);
      for (let i = 0; i < 4; i++) copyFileSync(join(fx, 'hills.jpg'), join(d, `${name} ${i}.jpg`));
      await answer(d);
      await page.getByRole('region', { name: 'Files' }).getByRole('button', { name: 'Choose a folder' }).click();
    };
    await ask({ do: 'setSettings', settings: { ...(await ask({ do: 'settings' })), resource: 'eco' } });
    await page.reload();
    await page.getByRole('button', { name: 'Batch', exact: true }).click();
    await batch('first');
    await page.getByRole('combobox', { name: 'Size' }).selectOption('longest');
    await answer(out);
    await page.getByRole('button', { name: 'Run on 4 files' }).click();
    await page.getByRole('button', { name: 'Pause', exact: true }).click();
    await page.getByRole('radio', { name: /^What’s running/ }).click();
    const running = page.getByRole('region', { name: 'What’s running' });
    await running.getByText(/(haven’t|hasn’t) started/).waitFor();
    await running.getByRole('button', { name: 'Files' }).click();
    await running.getByRole('button', { name: 'Run first 3.jpg next' }).click();
    await shot('jobs');
    await running.getByRole('button', { name: 'Resume' }).click();
    await running.getByText('4 of 4 finished').waitFor({ timeout: 30000 });
    assert.equal(readdirSync(out).length, 4);

    await page.getByRole('button', { name: 'Settings' }).click();
    await shot('settings');
    await page.getByRole('radio', { name: 'Automatic' }).click();
    await page.getByText('Follows this computer').waitFor();
    await page.getByRole('tab', { name: 'Privacy' }).click();
    const fast = join(home, 'fast disk');
    mkdirSync(fast);
    await answer(fast);
    await page.getByRole('button', { name: 'Choose a folder' }).click();
    await page.getByText('In “fast disk”.').waitFor();
    await shot('settings-privacy');
    assert.deepEqual(readdirSync(fast), ['QuireHut temporary files']);
    await page.getByRole('button', { name: 'Use the usual folder' }).click();
    await page.getByText('In the app’s own folder.').waitFor();
  },

  /** The sidebar credit opens one fixed page, once for each deliberate activation, and stays out of results. */
  async credit({ page, log, tool, choose, press, saveAs, shot, post, told }) {
    const visits = async () => (await log()).filter((l) => l.startsWith('visit ')),
      link = page.getByRole('link', { name: '© Golam Sorwar', exact: true });
    const contrast = () =>
      link.evaluate((e) => {
        const light = (c) => {
          const [r, g, b] = c
            .match(/[\d.]+/g)
            .map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        const [a, b] = [getComputedStyle(e).color, getComputedStyle(e.closest('nav')).backgroundColor]
          .map(light)
          .sort((x, y) => y - x);
        return (a + 0.05) / (b + 0.05);
      });
    await link.waitFor();
    assert.equal(await link.innerText(), '© Golam Sorwar');
    assert.equal(await link.getAttribute('href'), 'https://golamsorwar.com/');
    assert.equal(await page.locator('nav.side footer').innerText(), '© Golam Sorwar', 'nothing else in the footer');
    const below = async () => {
      const lowest = await page.locator('nav.side ul').last().boundingBox();
      return (await link.boundingBox()).y >= lowest.y + lowest.height;
    };
    assert.ok(await below(), 'below Settings and Collapse');
    await link.hover();
    await shot('credit-light');
    await tool('Merge');
    await choose('survey.pdf', 'hills.jpg');
    await press('Merge');
    const made = readFileSync(await saveAs('merged.pdf'), 'latin1');
    assert.ok(!/golam|sorwar/i.test(made), 'the credit is in a result');
    await page.getByRole('button', { name: 'Home', exact: true }).click();
    assert.deepEqual(await visits(), [], 'nothing opens at start, on hover, on saving or on changing tabs');

    await link.click();
    await page.waitForTimeout(100);
    assert.equal((await visits()).length, 1);
    await link.focus();
    await page.keyboard.press('Enter');
    await page.waitForTimeout(100);
    assert.deepEqual(await visits(), Array(2).fill('visit https://golamsorwar.com/'));
    await link.click({ button: 'middle' });
    await link.click({ button: 'right' });
    await page.waitForTimeout(100);
    assert.equal((await visits()).length, 2, 'other mouse buttons do nothing');
    assert.equal(page.context().pages().length, 1, 'no page opens inside the application');

    await page.getByRole('button', { name: 'Collapse the sidebar' }).click();
    assert.equal(await link.innerText(), '©');
    assert.equal(await link.getAttribute('title'), '© Golam Sorwar');
    await link.press('Enter');
    await page.waitForTimeout(100);
    assert.equal((await visits()).length, 3);
    await shot('credit-collapsed');
    await page.getByRole('button', { name: 'Expand the sidebar' }).click();
    assert.equal(await link.innerText(), '© Golam Sorwar');

    // 200% zoom of the smallest window leaves half its size in each direction.
    for (const [width, height] of [
      [900, 600],
      [640, 400],
      [512, 320],
    ]) {
      await page.setViewportSize({ width, height });
      await page.locator('.credit.compact').waitFor();
      assert.equal(await link.innerText(), '©');
      for (const it of [link, page.getByRole('button', { name: 'Settings', exact: true })]) {
        const b = await it.boundingBox();
        assert.ok(b.y >= 0 && b.y + b.height <= height, `out of reach at ${width} × ${height}`);
      }
      assert.ok(await below());
      await page.getByRole('button', { name: 'Batch', exact: true }).focus();
      const b = await page.getByRole('button', { name: 'Batch', exact: true }).boundingBox();
      assert.ok(b.y + b.height <= height, 'the places scroll into view');
      await shot(`credit-${width}`);
    }
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.locator('.credit:not(.compact)').waitFor();
    assert.ok((await contrast()) >= 4.5);
    const now = await post('/call', { do: 'settings' });
    await post('/call', { do: 'setSettings', settings: { ...now, theme: 'dark' } });
    await page.waitForTimeout(300);
    assert.ok((await contrast()) >= 4.5);
    await shot('credit-dark');

    // Without a browser the address can be copied.
    await page.route('**/call', (r) =>
      r.request().postData()?.includes('openWebsite')
        ? r.fulfill({ status: 400, json: { code: 'io', detail: 'not found' } })
        : r.continue(),
    );
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await link.click();
    await Promise.all([told('Link copied'), page.getByRole('button', { name: 'Copy link' }).click()]);
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), 'https://golamsorwar.com/');
  },

  /** Written requirements are planned, met and checked on the saved file, and a failure is never shown as success. */
  async prepare({ page, tool, choose, press, view, saveAs, shot, out, post, told }) {
    await tool('Prepare for upload');
    await choose('portrait.jpg');
    const field = (name) => view().getByLabel(name, { exact: true });
    await field('Hidden details').selectOption('keep-date');
    await field('Format').selectOption('bmp');
    await view()
      .getByText(/files are written without a capture date/)
      .first()
      .waitFor();
    assert.ok(await view().getByRole('button', { name: 'Prepare', exact: true }).isDisabled(), 'contradictions stop the run');
    await shot('prepare-clash');
    await field('Hidden details').selectOption('remove');
    await field('Format').selectOption('jpeg');
    await field('Largest file').fill('60');
    await view().getByRole('switch', { name: 'Must stay below this size' }).click();
    await view().getByRole('switch', { name: 'Plain background' }).click();
    await field('For you to check').fill('Eyes are open');
    await press('Crop portrait.jpg');
    await page.getByRole('dialog').getByRole('button', { name: 'Use this crop' }).waitFor();
    await page.waitForTimeout(500);
    await page.locator('.dialog [aria-label^="Part to keep"]').first().focus();
    for (let i = 0; i < 5; i++) await page.keyboard.press('Shift+ArrowUp');
    await shot('prepare-crop');
    await page.getByRole('button', { name: 'Use this crop' }).click();
    await view().getByText('Cropped').waitFor();
    await press('Save as a preset');
    await page.getByLabel('Name', { exact: true }).fill('Badge photo');
    await Promise.all([
      told('Preset saved'),
      page.getByRole('dialog').getByRole('button', { name: 'Save', exact: true }).click(),
    ]);
    await page.waitForTimeout(300);
    await shot('prepare');
    await press('Prepare');
    await view().getByText('1 point for you to check').waitFor({ timeout: 60000 });
    assert.equal(await view().getByText('Meets everything you asked for').count(), 0);
    await view().getByLabel('I checked this').check();
    await view().getByText('Meets everything you asked for').waitFor();
    await shot('prepare-done');
    await page.waitForTimeout(100);
    const at = await (async () => {
      await page.evaluate(() => 0);
      const to = join(out, 'badge.jpg');
      await post('/shell', [to]);
      await press('Save as…');
      await view().getByText('Checked again on the saved file.').waitFor();
      return to;
    })();
    const made = readFileSync(at);
    assert.ok(made.length < 60_000 && made[0] === 0xff && made[1] === 0xd8);
    assert.ok(!made.includes('Exif'), 'hidden details are gone');

    // A result that fails a check is not offered as a success.
    await page.route('**/call', (r) =>
      r.request().postData()?.includes('"verify"')
        ? r.fulfill({ json: [{ check: 'pixels', state: 'failed', wanted: '600 × 600', found: '599 × 600' }] })
        : r.continue(),
    );
    await press('Change settings');
    await press('Prepare');
    await view().getByText('1 requirement not met').waitFor({ timeout: 60000 });
    assert.equal(
      await view()
        .getByText(/Ready to save|Meets everything/)
        .count(),
      0,
    );
    assert.equal(await view().locator('.tick.good, .btn.primary').count(), 0);
    await shot('prepare-failed');
    await page.unroute('**/call');

    // The preset opens from the batch page, where the same requirements are listed as a recipe.
    await page.getByRole('button', { name: 'Batch', exact: true }).click();
    await view().locator('summary').filter({ hasText: 'Recipes' }).click();
    await page
      .getByRole('button', { name: /^Badge photo/ })
      .first()
      .click();
    await view().getByRole('heading', { name: 'Prepare for upload' }).waitFor();
    // The values arrive a moment after the page does.
    await until(async () => (await field('Largest file').inputValue()) === '59.999', 'the preset fills the size limit');
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(300);
    await shot('prepare-small');
  },

  /** A typed request shows its steps, files and result before it runs; other words only search. */
  async ask({ page, answer, view, press, saveAs, shot, fx, tool, choose }) {
    const ask = async (text) => {
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type(text);
      await page.waitForTimeout(200);
    };
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.getByRole('button', { name: 'Save a copy' }).waitFor();
    await ask('extract pages 2-3 then compress below 1 MB');
    const row = page.getByRole('option').first();
    assert.match(await row.innerText(), /Keep pages 2-3, then Compress below 1 MB\s+survey\.pdf/s);
    await shot('ask');
    await page.keyboard.press('Enter');
    await view().getByRole('heading', { name: 'Steps' }).waitFor();
    assert.equal(await view().locator('ol.steps li').count(), 2);
    await shot('ask-steps');
    await press('Run these steps');
    const f = await saveAs('part.pdf');
    assert.match(execFileSync('pdfinfo', [f]).toString(), /Pages:\s+2\b/);
    await ask('extract pages 2-3 and send them away');
    await page.getByText(/isn’t something this box understands/).waitFor();
    await page.keyboard.press('Escape');

    // The same facts by hand: what is in a file, then every page on request.
    await tool('Check document');
    await choose('survey.pdf');
    await view().getByText('Page size', { exact: true }).waitFor();
    assert.equal(
      await view()
        .getByText(/can be selected/)
        .count(),
      0,
      'pages are only read when asked',
    );
    await press('Check every page');
    await view()
      .getByText(/pages? have text that can be selected/)
      .waitFor();
    await page.waitForTimeout(200);
    await shot('inspect');
    await page.keyboard.press('ControlOrMeta+w');
    await tool('Check document');
    await choose('hills.jpg');
    await view().getByText('Dimensions', { exact: true }).waitFor();
    await shot('inspect-picture');
  },

  /** Names and collisions are shown before a run, single files can differ, and results can go into one ZIP file. */
  async foresee({ page, answer, shot, out, view, fx, told }) {
    writeFileSync(join(out, 'hills.jpg'), 'older');
    await page.getByRole('button', { name: 'Batch', exact: true }).click();
    await answer('hills.jpg', 'valley.png', 'mark.png');
    await page.getByRole('button', { name: 'Choose files' }).click();
    await view().getByText('valley.png').waitFor();
    await view().getByRole('switch', { name: 'Treat some files differently' }).click();
    await view().getByLabel('Steps for mark.png').selectOption('skip');
    await answer(out);
    await page.getByRole('button', { name: 'Preview without running' }).click();
    const list = page.getByRole('list', { name: 'Expected names' });
    await list.waitFor();
    assert.match(await list.innerText(), /hills\.jpg\s+hills\.jpg\s+Exists\s+valley\.png\s+valley\.jpg\s+mark\.png\s+Left out/);
    assert.deepEqual(readdirSync(out), ['hills.jpg'], 'nothing ran');
    await shot('foresee');
    const ran = told('2 files completed');
    await Promise.all([ran, page.getByRole('button', { name: 'Run now' }).click()]);
    assert.equal(readdirSync(out).length, 3);
    assert.equal(readFileSync(join(out, 'hills.jpg'), 'utf8'), 'older', 'the older file is kept');
    await shot('foresee-done');
    await page.getByRole('button', { name: 'New batch' }).click();
    await view().getByRole('radio', { name: 'One ZIP file' }).click();
    await answer(join(out, 'all.zip'));
    const packed = told('saved in all.zip');
    await Promise.all([packed, page.getByRole('button', { name: /^Run on 3 files/ }).click()]);
    assert.match(execFileSync('unzip', ['-Z1', join(out, 'all.zip')]).toString(), /hills\.jpg\nvalley\.jpg/);

    // A large folder with folders inside: rows appear while scrolling, and earlier results are left out.
    await page.getByRole('button', { name: 'New batch' }).click();
    await view().getByRole('button', { name: 'Clear', exact: true }).click();
    const many = join(out, 'many'),
      results = join(many, 'results');
    mkdirSync(join(many, 'inner'), { recursive: true });
    mkdirSync(results);
    const tiny = readFileSync(join(fx, 'mark.png'));
    for (let i = 0; i < 400; i++) writeFileSync(join(many, i % 2 ? 'inner' : '.', `p${i}.png`), tiny);
    writeFileSync(join(results, 'p0.jpg'), readFileSync(join(fx, 'portrait.jpg')));
    await answer(many);
    await view().getByRole('button', { name: 'Choose a folder' }).click();
    await view().getByRole('heading', { name: '401 files' }).waitFor({ timeout: 30000 });
    assert.ok((await view().locator('.files li').count()) < 200, 'long lists are drawn in portions');
    await view().locator('.files li').last().scrollIntoViewIfNeeded();
    await page.waitForFunction(() => document.querySelectorAll('.files li').length > 200);
    await view().getByRole('radio', { name: 'Files in a folder' }).click();
    await answer(results);
    await view().locator('.dest').click();
    await page.getByRole('button', { name: 'Preview without running' }).click();
    await page.getByText('1 earlier result in that folder will be left out').waitFor();
    assert.match(await page.getByRole('dialog').innerText(), /400 files for “results”/);
    await page.getByRole('button', { name: 'Close', exact: true }).click();
    await view().getByRole('combobox', { name: 'Names' }).selectOption('neutral');
    await page.getByRole('button', { name: 'Preview without running' }).click();
    await list.getByText('file-2.jpg', { exact: true }).waitFor();
  },

  /** Saving into a folder where names are taken asks once, and nothing is overwritten unasked. */
  async collide({ page, tool, choose, press, answer, view, shot, out }) {
    writeFileSync(join(out, 'survey-compressed.pdf'), 'older');
    await tool('Compress PDF');
    await choose('survey.pdf', 'survey-revised.pdf');
    await press('Compress');
    const save = async (choice) => {
      await answer(out);
      await view()
        .getByRole('button', { name: /^Save (as|2 files)…$/ })
        .click();
      if (choice) await page.getByRole('dialog').getByRole('button', { name: choice }).click();
    };
    await view().getByText('Ready to save').waitFor({ timeout: 60000 });
    await save();
    await page.getByRole('heading', { name: '1 name already in out' }).waitFor();
    await shot('collide');
    await page.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
    assert.deepEqual(readdirSync(out), ['survey-compressed.pdf'], 'nothing is saved after Cancel');
    await save('Skip these');
    // The ZIP button also says “Save as” while both files are still drafts.
    const remaining = view().getByRole('button', { name: 'Save as…', exact: true });
    await remaining.waitFor();
    await until(() => remaining.isEnabled(), 'only the skipped draft remains after saving');
    assert.deepEqual(readdirSync(out).sort(), ['survey-compressed.pdf', 'survey-revised-compressed.pdf']);
    assert.equal(readFileSync(join(out, 'survey-compressed.pdf'), 'utf8'), 'older');
    execFileSync('qpdf', ['--check', join(out, 'survey-revised-compressed.pdf')]);
  },

  /** What makes a PDF large, a limit out of reach with ways to go on, and rebuilt pages whose loss was shown first. */
  async squeeze({ page, tool, choose, press, view, shot, saveAs, fx }) {
    const before = digest(join(fx, 'scans.pdf'));
    await tool('Compress PDF');
    await choose('scans.pdf');
    const sizes = view().getByRole('region', { name: 'What makes it large' });
    await sizes.getByRole('heading', { name: 'Largest parts' }).waitFor({ timeout: 60000 });
    assert.match(await sizes.innerText(), /Scanned text.*at 200 DPI/s);
    await shot('squeeze');
    // A common size keeps “under” once it was chosen.
    await press('1 MB');
    await view().getByLabel('Size limit, at most or under').selectOption('under');
    await press('500 KB');
    await view().getByText('499,999 bytes or fewer').waitFor();
    await view().getByLabel('Size limit', { exact: true }).fill('20');
    await view().getByLabel('Size limit, unit').selectOption('KB');
    await press('Compress');
    await view()
      .getByText(/^The smallest acceptable result is/)
      .waitFor({ timeout: 120000 });
    await view().getByRole('heading', { name: 'What you can do' }).waitFor();
    await shot('squeeze-missed');
    const smallest = await view()
      .getByRole('button', { name: /^Allow \d/ })
      .innerText();
    // The closest size that was tested can be taken as it is.
    await view()
      .getByRole('button', { name: /^Allow \d/ })
      .click();
    await view().getByText('Ready to save').waitFor({ timeout: 120000 });
    assert.equal(await view().locator('form.stack').count(), 0, 'the settings stand beside a finished result');
    await press('See what is still large');
    const rest = view().getByRole('region', { name: 'What is still large' });
    await rest.getByRole('heading', { name: 'Largest parts' }).waitFor({ timeout: 60000 });
    assert.match(await rest.innerText(), /small print/);
    await shot('squeeze-result');
    const small = await saveAs('scans-small.pdf');
    const unit = /([\d.,]+) (KB|MB)/.exec(smallest);
    assert.ok(readFileSync(small).length <= (Number(unit[1]) + 1) * (unit[2] === 'KB' ? 1000 : 1000000), smallest);
    execFileSync('qpdf', ['--check', small]);
    assert.equal(digest(join(fx, 'scans.pdf')), before, 'the original changed');

    // Rebuilding shows what is lost, asks, and can make the pages searchable again.
    await page.getByRole('button', { name: 'Close Compress PDF' }).click();
    await tool('Compress PDF');
    await choose('survey.pdf');
    await view().getByLabel('Compression').selectOption('reconstruct');
    await view().getByRole('heading', { name: 'What rebuilding removes' }).waitFor();
    await view()
      .getByText(/pages? with text to search and copy/)
      .waitFor({ timeout: 60000 });
    await press('Compress');
    await view().getByText('Approve the loss of interactive content to proceed').waitFor();
    await view().getByRole('switch', { name: 'I agree to turn pages into images' }).click();
    await view().getByRole('switch', { name: 'Recognise text in the new pages' }).click();
    await shot('squeeze-rebuild');
    await press('Compress');
    const rebuilt = await saveAs('survey-rebuilt.pdf');
    assert.match(execFileSync('pdftotext', [rebuilt, '-']).toString(), /valley survey covered twelve sites/i);
  },

  /** A missing language keeps its place, files are tried before they are kept, and nothing else stands in. */
  async languages({ page, answer, shot, out, post, tool, choose, press, view, told }) {
    const model = ['/usr/share/tesseract-ocr/5', '/opt/homebrew/share', '/usr/local/share']
      .map((dir) => join(dir, 'tessdata/por.traineddata')).find((file) => existsSync(file));
    assert.ok(model, 'this flow needs the Portuguese model of the system');
    const { installed, models } = await post('/call', { do: 'languages' });
    const missing = models.filter((m) =>
      m.kind === 'language' && m.files.length && !installed.some((i) => i.id === m.id) && !['eng', 'ben', 'por'].includes(m.id));
    const first = missing.find((m) => m.id === 'cym') ?? missing[0];
    const second = missing.find((m) => m.id === 'gle' && m !== first) ?? missing.find((m) => m !== first);
    assert.ok(first && second, 'two absent OCR models are needed for missing-language checks');
    const query = second.id === 'gle' ? 'gaeilge' : second.name;
    await post('/call', {
      do: 'setSettings',
      settings: { ...(await post('/call', { do: 'settings' })), ocrLanguages: [first.id, 'eng'], ocrFavourites: ['ben'] },
    });
    await tool('Recognise text');
    await choose('scans.pdf');
    const chosen = view().getByRole('group', { name: 'Languages in the document' });
    await chosen.getByText(first.name).waitFor();
    await chosen.getByText('Not installed').waitFor();
    await press('Recognise text');
    await view().getByText(`Text recognition for ${first.name} isn’t installed`).waitFor();
    await press('Back to settings');
    await view().getByRole('button', { name: `Remove ${first.name}` }).click();
    const add = view().getByRole('searchbox', { name: 'Add a language' });
    await add.fill('bangla');
    await page.keyboard.press('Enter');
    await view().getByRole('button', { name: 'Move Bengali up' }).click();
    await shot('languages-chosen');
    await add.fill(query);
    await view()
      .getByRole('button', { name: new RegExp('^' + second.name.split(' (')[0]) })
      .click();
    const dialog = page.getByRole('dialog', { name: 'Recognition languages' });
    assert.equal(await dialog.getByRole('searchbox').inputValue(), query);
    await dialog
      .getByText(/^Not installed/)
      .first()
      .waitFor();
    writeFileSync(join(out, 'gle.traineddata'), 'this is no model');
    await answer(join(out, 'gle.traineddata'), model);
    await dialog.getByRole('button', { name: 'Add files…' }).click();
    await dialog.getByText('gle.traineddata wasn’t added').waitFor({ timeout: 30000 });
    await dialog.getByRole('searchbox').fill('português');
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).waitFor();
    await shot('languages-dialog');
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).click();
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).waitFor({ state: 'detached' });
    assert.ok(existsSync(model), 'the file of the system was removed');
    await dialog.getByRole('button', { name: 'Done' }).click();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('tab', { name: 'Text recognition' }).click();
    await page.getByRole('button', { name: 'Add or remove a language' }).click();
    await page.getByRole('radio', { name: 'All', exact: true }).click();
    await page.getByRole('button', { name: 'Yiddish is a favourite' }).waitFor();
    await Promise.all([told('Every language works', 60000), page.getByRole('button', { name: 'Check all' }).click()]);
    await shot('settings-languages');
  },

  /** A missing model leads to the place where it is added, and is used after that. FF_COMPONENT_TESTS names a bundle. */
  async models({ page, answer, shot, out, tool, choose, press, saveAs, view, told }) {
    const real = process.env.FF_COMPONENT_TESTS;
    writeFileSync(
      join(out, 'notice.md'),
      '# Notice\n\nThe contract ends on 31 March 2027. The rent is 1,250.50 euro.\n\n- Pay by bank transfer\n',
    );
    await tool('Ask a document');
    await choose('survey.pdf');
    await view().getByRole('textbox', { name: 'Question' }).fill('How was the survey made?');
    await shot('ask');
    await press('Find passages');
    assert.match(readFileSync(await saveAs('passages.md'), 'utf8'), /^> .+\n>\n> — page \d/m);

    await tool('Enlarge and restore');
    await view().getByText('This needs a picture model that isn’t installed.').waitFor();
    await shot('restore-missing');
    await press('Add models from this computer');
    await page.getByRole('tab', { name: 'Extras', selected: true }).waitFor();

    await tool('Translate');
    await choose(join(out, 'notice.md'));
    await view().getByText('Not installed: English to German').waitFor();
    await shot('translate-missing');
    await press('Translate');
    await view().getByText('The translation model en to de isn’t installed').waitFor();
    await press('Back to settings');
    await press('Add models from this computer');
    const dialog = page.getByRole('dialog', { name: 'Translation and pictures' });
    writeFileSync(join(out, 'model.bin'), 'this is no model');
    await answer(join(out, 'model.bin'));
    await dialog.getByRole('button', { name: 'Add files…' }).click();
    await dialog.getByText('model.bin wasn’t added').waitFor();
    await shot('models-dialog');
    if (!real) return skip('stopped before adding a real model, because FF_COMPONENT_TESTS is not set');
    await answer(real);
    await dialog.getByRole('button', { name: 'Add a folder…' }).click();
    await dialog.getByRole('button', { name: 'Remove English to German' }).waitFor({ timeout: 60000 });
    await dialog.getByRole('button', { name: 'Done' }).click();
    await shot('translate-ready');
    await press('Translate');
    const html = readFileSync(await saveAs('notice-de.html'), 'utf8');
    assert.match(html, /31\. März 2027/);
    await shot('translate-done');
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('tab', { name: 'Extras' }).click();
    await page.getByRole('searchbox', { name: 'Search by name' }).scrollIntoViewIfNeeded();
    await shot('settings-models');
    await Promise.all([told('Everything works', 60000), page.getByRole('button', { name: 'Check all' }).click()]);
  },

  /** Uncertain words are shown with their picture, and what was typed is what the PDF says. */
  async review({ page, shot, tool, choose, press, saveAs, view }) {
    await tool('Check recognised text');
    await choose('scans.pdf');
    await press('Read the first page');
    const word = view().getByRole('textbox', { name: 'Text of this word' });
    await view()
      .getByText(/\d+ uncertain word/)
      .waitFor({ timeout: 60000 });
    await page.waitForTimeout(900);
    await shot('review');
    for (let i = 0; i < 40 && (await word.count()); i++) {
      const on = (await view().locator('.word.on').boundingBox()).y;
      const sheet = await view().locator('.surface').boundingBox();
      // Only the worn line is wrong; its first damaged word gets the name.
      await word.fill(
        (on - sheet.y) / sheet.height > 0.6 && !(await view().getByRole('button', { name: 'Margareta' }).count())
          ? 'Margareta'
          : '',
      );
      await word.press('Enter');
      await page.waitForTimeout(60);
    }
    await view()
      .getByText(/none uncertain/)
      .waitFor();
    assert.ok(await view().getByRole('button', { name: 'Margareta' }).count(), 'the worn word was never offered');
    // A word the engine never saw is drawn on the page and lands on its line.
    await view().getByRole('button', { name: 'Add a missed word' }).click();
    const by = await view().getByRole('button', { name: 'Margareta' }).boundingBox();
    await page.mouse.move(by.x + by.width + 6, by.y);
    await page.mouse.down();
    await page.mouse.move(by.x + by.width + 60, by.y + by.height, { steps: 3 });
    await page.mouse.up();
    await word.fill('overlooked');
    await word.press('Enter');
    await view().getByRole('button', { name: 'Next page' }).click();
    await view().getByText('Page 2 of 2').waitFor();
    await view().getByRole('button', { name: 'Delivery', exact: true }).waitFor({ timeout: 60000 });
    await page.waitForTimeout(900);
    await view().getByRole('button', { name: 'receipt', exact: true }).click();
    await word.fill('receipt-two');
    await page.waitForTimeout(300);
    await shot('review-sideways');
    await word.press('Enter');
    await press('Create searchable PDF');
    const text = execFileSync('pdftotext', [await saveAs('checked.pdf'), '-']).toString();
    assert.equal(text.match(/Margareta/g)?.length, 1);
    assert.match(text, /Margareta overlooked/);
    assert.equal(text.match(/receipt-two/g)?.length, 1);
    assert.equal(text.match(/Delivery/g)?.length, 2);
  },

  /** Comments with answers and a decision, bookmarks, jumping, and pages carried to another PDF. */
  async reviewing({ page, answer, shot, out, told }) {
    const panel = page.locator('.host:visible .inspector'),
      mode = (name) => page.locator('.host:visible .strip').getByRole('tab', { name, exact: true }).click();
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();

    const jump = page.getByRole('textbox', { name: 'Go to page' });
    await jump.fill('4');
    await jump.press('Enter');
    await until(async () => (await jump.inputValue()) === '4', 'page 4 is shown');
    await jump.fill('99');
    await jump.press('Enter');
    await page.getByText('There is no such page').waitFor();
    await jump.fill('1');
    await jump.press('Enter');
    await until(async () => (await jump.inputValue()) === '1', 'page 1 is shown');

    await page.getByRole('tab', { name: 'Bookmarks' }).click();
    await page.locator('.outline').getByRole('button', { name: 'Appendices', exact: true }).click();
    await page.getByRole('button', { name: 'One level down' }).click();
    await until(
      async () => /12px/.test((await page.locator('.outline .mark').nth(1).getAttribute('style')) ?? ''),
      'the bookmark moves under the first',
    );
    await shot('bookmarks');

    await mode('Comment');
    await panel.getByRole('textbox', { name: 'Your name on new comments' }).fill('Ana');
    await panel.getByRole('textbox', { name: 'Your name on new comments' }).press('Tab');
    await panel.getByRole('button', { name: 'Note', exact: true }).click();
    await jump.fill('1');
    await jump.press('Enter');
    // The click counts only once the view stands still at the first page.
    let sheet = null;
    await until(async () => {
      const last = sheet?.y;
      sheet = await page.locator('.pages .layer').first().boundingBox();
      return sheet?.y > 0 && sheet.y === last;
    }, 'page 1 stands still');
    await page.mouse.click(sheet.x + 300, sheet.y + 120);
    await panel.getByRole('textbox', { name: 'Comment, optional' }).fill('Check this number');
    await panel.getByRole('button', { name: 'Add', exact: true }).click();
    const all = panel.getByRole('region', { name: 'All comments' });
    await all.getByRole('button', { name: /Check this number/ }).click();
    await all.getByRole('textbox', { name: 'Reply' }).fill('It is right');
    await all.getByRole('button', { name: 'Reply', exact: true }).click();
    await all.getByText('It is right').waitFor();
    await all.getByRole('combobox', { name: 'Decision', exact: true }).selectOption('accepted');
    await all.getByText(/Accepted by Ana/).waitFor();
    await shot('comments');
    await answer(join(out, 'notes.csv'));
    await all.getByRole('combobox', { name: 'Export comments' }).selectOption('csv');
    await until(() => existsSync(join(out, 'notes.csv')), 'the list is saved');
    const list = readFileSync(join(out, 'notes.csv'), 'utf8');
    assert.ok(/Check this number/.test(list) && /It is right/.test(list) && /Ana/.test(list), list);

    // Two pages go to another open PDF without the mouse.
    await answer('form.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.tabs .tab').nth(1).waitFor();
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to survey.pdf' }).click();
    await mode('Pages');
    await page.locator('.host:visible .grid').getByRole('button', { name: 'Page 1', exact: true }).click();
    await panel.getByText('Copy to another document').click();
    await shot('page-tools');
    await Promise.all([told('1 page copied'), panel.getByRole('button', { name: 'Copy 1 page to the end' }).click()]);
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to form.pdf' }).click();
    await page.locator('.host:visible').getByText('of 2', { exact: true }).waitFor();
  },

  /** Changed words and numbers, the overlay and a report. */
  async comparing({ page, answer, shot, tool, choose, press, view, out }) {
    await tool('Compare documents');
    await choose('survey.pdf', 'survey-revised.pdf');
    await press('Compare');
    await view().getByRole('heading', { name: '2 pages changed' }).waitFor({ timeout: 60000 });
    await view()
      .getByRole('button', { name: /Page 2/ })
      .click();
    await view().locator('.change').filter({ hasText: '121' }).filter({ hasText: '134' }).click();
    await view().locator('.mark.on').first().waitFor();
    await page.waitForTimeout(900);
    await shot('compare-side');
    await view().getByRole('radio', { name: 'Overlay' }).click();
    await page.waitForTimeout(700);
    await shot('compare-overlay');
    await answer(join(out, 'differences.csv'));
    await view().getByRole('combobox', { name: 'Save a report' }).selectOption('csv');
    await until(() => existsSync(join(out, 'differences.csv')), 'the report is saved');
    assert.match(readFileSync(join(out, 'differences.csv'), 'utf8'), /121.*134/);
    // An ignored place no longer counts.
    await view().getByRole('radio', { name: 'Side by side' }).click();
    await view().getByRole('button', { name: 'Ignore this place on all pages' }).click();
    await view().getByRole('button', { name: 'Compare again' }).click();
    await view().getByRole('heading', { name: '1 page changed' }).waitFor({ timeout: 60000 });
  },

  /** Sheets for printing keep their letters. */
  async printing({ page, answer, shot, out }) {
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.pages canvas').first().waitFor();
    await page.keyboard.press('ControlOrMeta+p');
    const box = page.getByRole('dialog', { name: 'Print' });
    await box.getByText('Side 1 of 6').waitFor({ timeout: 60000 });
    await box.getByLabel('Layout').selectOption('booklet');
    await box.getByText('Side 1 of 4').waitFor({ timeout: 60000 });
    await page.waitForTimeout(700);
    await shot('print');
    await answer(join(out, 'booklet.pdf'));
    await box.getByRole('button', { name: 'Save as PDF…' }).click();
    await until(() => existsSync(join(out, 'booklet.pdf')), 'the booklet is saved');
    const f = join(out, 'booklet.pdf');
    assert.match(execFileSync('pdffonts', [f]).toString(), /Helvetica/);
    assert.match(execFileSync('pdftotext', ['-f', '1', '-l', '1', f, '-']).toString(), /Valley Survey/);
    // What a printer can do, a preset of one's own, and backs printed by hand, with programs in place of the real ones.
    const sent = () => readFileSync(join(process.env.FF_PRINTING, 'sent.txt'), 'utf8');
    await box.getByText('Ready · media low').waitFor();
    await box.getByLabel('Preset', { exact: true }).selectOption('Two pages on a sheet');
    await box.getByRole('combobox', { name: 'Paper', exact: true }).selectOption('a4');
    await box.getByText('Side 1 of 3').waitFor({ timeout: 60000 });
    await box.getByText('leaves up to').waitFor();
    await box.getByRole('button', { name: 'Use it as the margin' }).click();
    await box.getByText('leaves up to').waitFor({ state: 'detached' });
    await box.getByLabel('Tray').selectOption({ label: 'Large tray' });
    await box.getByRole('button', { name: 'Save these settings as a preset' }).click();
    await box.getByLabel('Name of the preset').fill('Office two-up');
    await box.getByRole('button', { name: 'Save', exact: true }).click();
    await box.getByRole('button', { name: 'Delete the preset Office two-up' }).waitFor();
    await box.getByLabel('Two-sided').selectOption('hand');
    await box.getByText('Side 1 of 2').waitFor({ timeout: 60000 });
    await page.waitForTimeout(500);
    await shot('print-hand');
    await box.getByRole('button', { name: 'Print the fronts' }).click();
    await box.getByText('Leave it as it lies').waitFor();
    assert.match(sent(), /-o\nsides=one-sided\n/);
    assert.match(sent(), /-o\nPageSize=A4\n-o\nInputSlot=Tray2\n/);
    const text = (n) => execFileSync('pdftotext', ['-f', n, '-l', n, join(process.env.FF_PRINTING, 'sent.pdf'), '-']).toString();
    assert.match(text('1'), /Valley Survey/);
    assert.match(text('2'), /Appendix 4/);
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(700);
    await shot('print-hand-small');
    await box.getByRole('button', { name: 'Print the backs' }).click();
    await box.waitFor({ state: 'detached', timeout: 60000 });
    // Three sides on two sheets: the empty back of the last one is drawn first.
    assert.equal(text('1').trim(), '');
    assert.doesNotMatch(text('2'), /Valley Survey|Appendix 4/);
  },

  /** Splitting shows its files first, a picture goes on every page of several PDFs, and the structure of a document. */
  async assembling({ page, answer, shot, out, tool, choose, press, saveAs, view }) {
    await tool('Split');
    await choose('survey.pdf');
    await view().getByRole('heading', { name: '6 files' }).waitFor();
    await view().getByLabel('Split by').selectOption('bookmarks');
    await view().getByRole('heading', { name: '2 files' }).waitFor();
    await view().getByText('page 3-6').waitFor();
    await shot('split-plan');

    await tool('Picture watermark for PDF');
    await choose('survey.pdf');
    await answer('mark.png');
    await view().getByRole('button', { name: 'Choose…', exact: true }).click();
    await press('Add picture');
    const f = await saveAs('marked.pdf');
    assert.ok(/image/.test(execFileSync('pdfimages', ['-list', '-f', '6', '-l', '6', f]).toString()));
    assert.match(execFileSync('pdftotext', [f, '-']).toString(), /Appendix 4/);

    // Reading structure, a named place and a contents page in the editor.
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.locator('.host:visible .pages canvas').first().waitFor();
    const panel = page.locator('.host:visible .inspector');
    await panel.getByText('Reading structure', { exact: true }).click();
    await panel.getByRole('button', { name: 'Make a structure' }).click();
    await panel.getByText('Valley Survey', { exact: true }).nth(1).waitFor({ timeout: 30000 });
    await panel.getByLabel('Show', { exact: true }).selectOption('pictures');
    await panel.getByRole('textbox', { name: 'Description of the picture' }).first().fill('Hills in the evening');
    await panel.getByRole('button', { name: 'Save description' }).click();
    await until(async () => !(await panel.getByRole('button', { name: 'Save description' }).count()), 'the description is kept');
    await shot('structure');
    await panel.getByText('Named places', { exact: true }).click();
    await panel.getByRole('textbox', { name: 'Name for this page' }).fill('start');
    await panel.getByRole('button', { name: 'Add place' }).click();
    await panel.getByRole('button', { name: 'start', exact: true }).waitFor();
    await panel.getByText('Contents page', { exact: true }).click();
    await panel.getByRole('button', { name: 'Add contents page' }).click();
    await page.locator('.host:visible').getByText('of 7', { exact: true }).waitFor();
    await page.getByRole('button', { name: 'Area', exact: true }).click();
    const sheet = await page.locator('.host:visible .pages .layer').first().boundingBox();
    await page.mouse.move(sheet.x + 60, sheet.y + 60);
    await page.mouse.down();
    await page.mouse.move(sheet.x + 260, sheet.y + 180, { steps: 4 });
    await page.mouse.up();
    await until(
      async () => (await page.locator('.host:visible .pages .layer').first().boundingBox()).width > sheet.width * 1.5,
      'the area fills the window',
    );
    await shot('area');
    await answer(join(out, 'whole.pdf'));
    await page.getByRole('button', { name: 'Save a copy', exact: true }).click();
    await until(() => existsSync(join(out, 'whole.pdf')), 'the copy is saved');
    const w = join(out, 'whole.pdf');
    assert.match(execFileSync('pdfinfo', [w]).toString(), /Tagged:\s+yes/);
    assert.match(execFileSync('pdfinfo', ['-struct', w]).toString(), /H1|Figure/);
    assert.match(execFileSync('pdfinfo', ['-dests', w]).toString(), /"start"/);
  },

  /** Tables are found, a column line is moved with the keyboard, and the cells are checked before export. */
  async tables({ page, shot, tool, choose, press, saveAs, view, home, out }) {
    const pdf = join(home, 'ledger.pdf');
    execFileSync('python3', [join(root, 'tests/fixtures/ledger.py'), pdf]);
    await tool('Choose tables in a PDF');
    await choose(pdf);
    await press('Find tables');
    await view().getByText('add up to').waitFor({ timeout: 60000 });
    await view().getByText('1 cell to check').waitFor();
    assert.equal(await view().locator('.preview tr').count(), 62, 'both pages are one table');
    await page.waitForTimeout(900);
    await shot('tables');
    const lines = view().getByRole('slider', { name: /^Column line/ });
    assert.equal(await lines.count(), 4);
    await lines.nth(0).focus();
    await page.keyboard.press('Shift+ArrowRight');
    await page.keyboard.press('Delete');
    await until(async () => (await lines.count()) === 3, 'the column line is removed');
    await until(async () => (await view().locator('.preview tr').nth(1).locator('td').count()) === 4, 'the cells are joined');
    await press('Add a column line');
    await until(async () => (await lines.count()) === 4, 'a column line is added');
    // Rows work in the same way.
    await view().getByRole('radio', { name: 'Rows' }).click();
    const rows = view().getByRole('slider', { name: /^Row line/ }),
      count = () => view().locator('.preview tr').count(),
      between = await rows.count();
    assert.ok(between > 20, `${between} row lines`);
    await until(async () => (await count()) === 62, 'the preview is up to date');
    await shot('tables-rows');
    await rows.nth(3).focus();
    await page.keyboard.press('Shift+ArrowDown');
    await page.keyboard.press('Delete');
    await until(async () => (await rows.count()) === between - 1, 'the row line is removed');
    await until(async () => (await count()) === 61, 'two rows are one');
    await press('Add a row line');
    await until(async () => (await rows.count()) === between, 'a row line is added');
    // Whether a part goes on with the table before it is up to the person.
    await view().getByRole('button', { name: 'Next page' }).click();
    const on = view().getByRole('switch', { name: /^Goes on with the table before it/ });
    await on.waitFor();
    assert.equal(await on.getAttribute('aria-checked'), 'true');
    await shot('tables-join');
    await on.click();
    await until(async () => (await count()) < 60, 'the second page is a table of its own');
    await on.click();
    await until(async () => (await count()) === 62, 'the pages are one table again');
    await view().getByRole('button', { name: 'Previous page' }).click();
    await view().getByRole('radio', { name: 'Columns' }).click();
    await press('Remove this area');
    await until(async () => (await lines.count()) === 0, 'the area is removed');
    // Drawing a frame over the table on the first page reads that part again.
    const b = await view().locator('.surface').boundingBox(),
      pane = await view().locator('.pane').boundingBox();
    await page.mouse.move(b.x + b.width * 0.08, b.y + b.height * 0.13);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width * 0.92, Math.min(b.y + b.height * 0.4, pane.y + pane.height - 8), { steps: 6 });
    await page.mouse.up();
    await until(async () => (await view().locator('.preview tr').count()) > 3, 'the drawn area is read');
    await until(async () => (await lines.count()) === 4, 'the columns of the drawn area can be moved');
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(500);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    assert.ok(wide <= 0, `tables are ${wide}px too wide`);
    await shot('tables-small');
    await press('Create Excel file');
    const x = await saveAs('ledger.xlsx');
    const said = execFileSync('python3', [
      '-I',
      '-c',
      "import sys;from openpyxl import load_workbook;w=load_workbook(sys.argv[1]).worksheets[0];print([c.data_type for r in w for c in r].count('f'),w['A2'].value)",
      x,
    ]).toString();
    assert.match(said, /^0 0000/);
    assert.deepEqual(readdirSync(out), ['ledger.xlsx']);
  },

  /** A saved web page takes only the pictures that were chosen, and says which are missing. */
  async webpage({ answer, tool, choose, press, saveAs, view, home, shot }) {
    const file = join(home, 'page.html');
    writeFileSync(file, '<h1>Saved page</h1><img src="page_files/mark.png" width="80"><img src="page_files/other.png">');
    await tool('Web page or text to PDF');
    await choose(file);
    await answer('mark.png');
    await press('Choose files…');
    await view().getByRole('button', { name: 'Remove mark.png' }).waitFor();
    await shot('webpage');
    await press('Convert to PDF');
    await view()
      .getByText(/files you didn’t choose: other.png/)
      .waitFor({ timeout: 60000 });
    const pdf = await saveAs('page.pdf');
    assert.match(execFileSync('pdftotext', [pdf, '-']).toString(), /Saved page/);
    assert.equal(
      execFileSync('pdfimages', ['-list', pdf])
        .toString()
        .match(/^ +\d+ +\d+ image /gm)?.length,
      1,
    );
  },

  /** Several Markdown files become PDFs, with chosen pictures and settings that are kept under a name. */
  async markdown({ page, answer, tool, choose, press, out, view, home, shot }) {
    const one = join(home, 'README.MD'),
      two = join(home, 'notes.mdown');
    writeFileSync(
      one,
      '# Read me\r\n\r\n- [x] done\r\n\r\n![Mark](docs/mark.png)\r\n\r\n```mermaid\r\nflowchart TD\r\n  A --> B\r\n```\r\n\r\n## Use\r\n\r\n| a | b |\r\n|---|--:|\r\n| 1 | 2 |\r\n',
    );
    writeFileSync(two, '# Notes\n\nHello **world**\n');
    const before = readFileSync(one);
    await tool('Markdown to PDF');
    await choose(one, two);
    await view().getByText('notes.mdown').first().waitFor();
    await answer('mark.png');
    await press('Choose files…');
    await view().getByRole('button', { name: 'Remove mark.png' }).waitFor();
    await view().getByLabel('Start with a table of contents').click();
    await press('Save these settings…');
    await page.getByLabel('Name', { exact: true }).fill('Reports');
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await view().getByLabel('Start with a table of contents').click();
    await view().getByLabel('Saved settings').selectOption('');
    await view().getByLabel('Saved settings').selectOption('Reports');
    assert.equal(await view().getByRole('switch', { name: 'Start with a table of contents' }).isChecked(), true);
    await shot('markdown');
    await page.setViewportSize({ width: 900, height: 600 });
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await shot('markdown-small');
    await press('Convert to PDF');
    await answer(out);
    await view().getByRole('button', { name: 'Save 2 files…' }).click({ timeout: 60000 });
    await view().getByText('2 files saved').waitFor();
    assert.ok(readdirSync(out).includes('notes.pdf'));
    const pdf = join(out, 'README.pdf');
    const words = execFileSync('pdftotext', ['-layout', pdf, '-']).toString();
    assert.match(words, /Use\s*\.+\s*1[\s\S]*Read me|Read me[\s\S]*Use/);
    assert.doesNotMatch(words, /-->/, 'the drawing stands there, not its source');
    assert.match(words, /\bA\b[^]*\bB\b/);
    assert.deepEqual(readFileSync(one), before, 'the Markdown file stays as it was');
  },

  /** A Markdown document is opened, read, written, undone and saved, and both sides show the same place. */
  async write({ page, answer, home, view, shot, told, crash }) {
    const file = join(home, 'Größe.md'),
      first = readFileSync(join(root, 'crates/convert/tests/made/mixed.markdown'), 'utf8').replaceAll('\n', '\r\n');
    writeFileSync(
      file,
      `${first}\r\n${Array.from({ length: 120 }, (_, i) => `## Part ${i}\r\n\r\nWords of part ${i}.\r\n`).join('\r\n')}`,
    );
    const before = readFileSync(file);
    await page.getByRole('button', { name: 'Markdown Studio' }).click();
    await view().getByRole('heading', { name: 'Markdown Studio' }).waitFor();
    await shot('md-start');
    await answer(file);
    await view().getByRole('button', { name: 'Open…' }).click();
    const text = view().getByRole('textbox', { name: 'Markdown source' }),
      live = view().getByRole('document');
    await live.getByRole('heading', { name: 'Report' }).waitFor();
    await live.locator('.formula canvas').first().waitFor();
    await live.locator('td', { hasText: 'Milk | cream' }).waitFor();
    // Only what is near is drawn, so the preview goes there and back.
    // The wheel is what gives it the lead over the source; a place set by a script would be taken back.
    await live.hover();
    await page.mouse.wheel(0, 900);
    assert.equal(await live.locator('b').textContent(), 'Written');
    await page.mouse.wheel(0, -5000);
    await until(() => live.evaluate((e) => e.scrollTop === 0), 'the preview is at its beginning again');
    await shot('md-split');
    // Untouched, it is written back as it was.
    await Promise.all([told('Saved'), page.keyboard.press('ControlOrMeta+s')]);
    assert.deepEqual(readFileSync(file), before, 'an untouched document stays the same to the byte');

    // The words under the colours stand where the field shows them.
    const lines = await view().evaluate((v) => {
      const f = v.querySelector('textarea'),
        m = v.querySelector('.mirror');
      return [f.scrollHeight, m.offsetHeight, f.value === [...m.children].map((c) => c.textContent).join('\n')];
    });
    assert.ok(Math.abs(lines[0] - lines[1]) <= 2 && lines[2], `field and colours differ: ${lines}`);

    await text.focus();
    await page.keyboard.press('ControlOrMeta+Home');
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('\n## Ünï 👩‍👩‍👧\n\nHello *there* world');
    await live.getByText('Hello there world').waitFor();
    await shot('md-typed');
    await page.keyboard.press('ControlOrMeta+z');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => !(await text.inputValue()).includes('there world'), 'words go one after the other');
    assert.match(await text.inputValue(), /Hello/);
    for (let i = 0; i < 20; i++) await page.keyboard.press('ControlOrMeta+z');
    await until(async () => (await text.inputValue()).replaceAll('\n', '\r\n') === before.toString(), 'everything is taken back');
    await view().getByText('Saved', { exact: true }).waitFor();
    for (let i = 0; i < 20 && !/Hello/.test(await text.inputValue()); i++) await page.keyboard.press(process.platform === 'darwin' ? 'Meta+Shift+z' : 'ControlOrMeta+y');

    // Letters put together by an input method come as one step, and nothing disturbs them before that.
    const ime = await page.context().newCDPSession(page),
      calm = await text.inputValue();
    await text.focus();
    await page.keyboard.press('ControlOrMeta+End');
    for (const w of ['k', 'か', 'かn', 'かん', '漢'])
      await ime.send('Input.imeSetComposition', { text: w, selectionStart: w.length, selectionEnd: w.length });
    await ime.send('Input.insertText', { text: '漢字' });
    await until(async () => (await text.inputValue()) === `${calm}漢字`, 'the finished word is there once');
    await live.getByText(/漢字$/).waitFor();
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => (await text.inputValue()) === calm, 'one step takes it back');

    // Outline, both-way scrolling and a click in the preview.
    await view().getByRole('list', { name: 'Outline' }).getByRole('button', { name: 'Part 60', exact: true }).click();
    const near = (where, words) =>
      until(async () => {
        const [a, b] = [await where.boundingBox(), await live.getByText(words, { exact: true }).boundingBox()];
        return a && b && b.y > a.y - 5 && b.y < a.y + 160;
      }, `${words} is on top`);
    await near(live, 'Part 60');
    await live.hover();
    await page.mouse.wheel(0, 2500);
    await page.waitForTimeout(500);
    const seen = await view().evaluate((v) => {
      const top = (e) => e.getBoundingClientRect().top;
      const s = v.querySelector('.source'),
        p = v.querySelector('.live');
      const line = [...s.querySelectorAll('.line')].find((x) => /^## Part/.test(x.textContent) && top(x) > top(s)),
        h = [...p.querySelectorAll('h2')].find((x) => top(x) > top(p));
      return [line.textContent.replace(/^## /, ''), h.textContent];
    });
    const n = seen.map((x) => Number(/\d+/.exec(x)[0]));
    assert.ok(Math.abs(n[0] - n[1]) <= 1 && n[0] > 62, `both sides show the same part: ${seen}`);
    await live.getByText(`Words of part ${n[1]}.`, { exact: true }).click({ position: { x: 5, y: 5 } });
    const at = await text.evaluate((f) => f.value.slice(0, f.selectionStart).split('\n').length);
    const want = (await text.inputValue()).split('\n').indexOf(`Words of part ${n[1]}.`) + 1;
    assert.equal(at, want, 'a click in the preview goes to its line');

    // The four views, by keyboard and by button.
    const mode = (name) => view().getByRole('radio', { name, exact: true }).click();
    await mode('Read');
    await shot('md-read');
    await mode('Source');
    await shot('md-source');
    await mode('Print preview');
    await view()
      .getByText(/^\d+ pages$/)
      .waitFor({ timeout: 60000 });
    await view().locator('.sheet canvas').first().waitFor();
    await shot('md-print');
    await page.setViewportSize({ width: 900, height: 600 });
    const field = view().getByLabel('Text size in points');
    assert.ok((await field.evaluate((e) => e.clientWidth)) > 30, 'the size can be read in a small window');
    await shot('md-print-small');
    for (const m of ['Source', 'Read', 'Print preview', 'Source and preview']) {
      await mode(m);
      await reachable(page, `${m} in the smallest window`);
    }
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await shot('md-small');

    // What was not saved is there again after a crash, and can be taken back.
    await page.keyboard.press('ControlOrMeta+Home');
    await page.waitForTimeout(400);
    await crash();
    await page.getByRole('button', { name: /^Open Größe\.md with its changes/ }).click();
    await until(async () => /Hello/.test(await text.inputValue()), 'the draft is back');
    await text.focus();
    await page.keyboard.press('ControlOrMeta+z');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => !/Hello/.test(await text.inputValue()), 'steps from before the crash can be taken back');
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+Shift+z' : 'ControlOrMeta+y');
    await until(async () => /Ünï/.test(await text.inputValue()), 'and made again');
    await page.getByRole('button', { name: /^Close Größe/ }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Save', exact: true }).click();
    await until(() => readFileSync(file, 'utf8').includes('Ünï 👩‍👩‍👧\r\n'), 'saved with its line ends');
  },

  /** A file that another program changes, renames and deletes, and one that is saved to another folder. */
  async outside({ page, answer, home, view, shot, told, drop, post, fx }) {
    const file = join(home, 'notes.md');
    writeFileSync(file, '# Notes\n\none\n\ntwo\n\nthree\n');
    await page.getByRole('button', { name: 'Markdown Studio' }).click();
    await answer(file);
    await view().getByRole('button', { name: 'Open…' }).click();
    const text = view().getByRole('textbox', { name: 'Markdown source' });
    await text.waitFor();
    const changed = told('changed by another program');
    writeFileSync(file, '# Notes\n\none\n\nTWO\n\nthree\n');
    await changed;
    await until(async () => /TWO/.test(await text.inputValue()), 'loaded again');
    await text.focus();
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('mine');
    writeFileSync(file, '# Notes\n\nONE\n\nTWO\n\nthree\n');
    await view().getByRole('button', { name: 'Compare…' }).click();
    const box = page.getByRole('dialog');
    await box.getByText('Both sides changed other places').waitFor();
    await shot('md-compare');
    await box.getByRole('button', { name: 'Keep both' }).click();
    await until(async () => (await text.inputValue()) === '# Notes\n\nONE\n\nTWO\n\nthree\nmine', 'both changes are there');
    await Promise.all([told('Saved'), page.keyboard.press('ControlOrMeta+s')]);
    assert.equal(readFileSync(file, 'utf8'), '# Notes\n\nONE\n\nTWO\n\nthree\nmine');
    renameSync(file, join(home, 'other.md'));
    await view().getByRole('button', { name: 'Go on with the new name' }).click();
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to other.md' }).waitFor();
    rmSync(join(home, 'other.md'));
    await view().getByText('The file was moved or deleted').waitFor();
    await view().getByRole('button', { name: 'Write it again' }).click();
    await until(() => existsSync(join(home, 'other.md')), 'written again');
    // Another folder: the address of a picture has to change.
    await text.focus();
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('\n\n![P](p.png)');
    mkdirSync(join(home, 'deep'));
    await answer(join(home, 'deep', 'copy.md'));
    await page.keyboard.press('ControlOrMeta+Shift+s');
    await box.getByText('../p.png').waitFor();
    await shot('md-moving');
    await box.getByRole('button', { name: 'Change them' }).click();
    await until(() => existsSync(join(home, 'deep/copy.md')), 'saved there');
    assert.match(readFileSync(join(home, 'deep/copy.md'), 'utf8'), /!\[P\]\(\.\.\/p\.png\)$/);
    // A document handed over by the system opens here, one tab for each.
    writeFileSync(join(home, 'handed.markdown'), '# Handed over\n');
    await drop(join(home, 'handed.markdown'));
    await view().getByRole('document').getByRole('heading', { name: 'Handed over' }).waitFor();
    assert.equal(await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: /^Switch to (handed|copy)/ }).count(), 2);
    // Only a drop asks to insert a picture into the note. Opening it from the system gets a separate tab.
    await drop('valley.png');
    await page.getByRole('dialog', { name: 'Put this picture beside the document?' }).getByRole('button', { name: 'Cancel' }).click();
    const sheet = join(home, 'Test #1.CSV');
    writeFileSync(sheet, 'Name,Count\nPine,3\n');
    await post('/open', [join(fx, 'valley.png'), sheet, join(fx, 'survey.pdf')]);
    const tabs = page.getByRole('navigation', { name: 'Open work' });
    await tabs.getByRole('button', { name: 'Switch to valley.png' }).waitFor();
    await tabs.getByRole('button', { name: 'Switch to survey.pdf' }).waitFor();
    await view().getByText('Test #1.CSV', { exact: true }).first().waitFor();
    assert.equal(readFileSync(sheet, 'utf8'), 'Name,Count\nPine,3\n');
    assert.equal(readFileSync(join(home, 'handed.markdown'), 'utf8'), '# Handed over\n');
  },

  /** Tables and lists are changed in the source: by keys, by commands, by pasting and by a repair that is looked at first. */
  async grids({ page, answer, home, view, shot }) {
    const file = join(home, 'tables.md');
    writeFileSync(
      file,
      '# Tables\n\n| Name | Sum |\n|---|--:|\n| b | 10 |\n| a | 9 |\n\nText\n\n| x | y |\n|---|---|\n| 1 | `a|b` | 3 |\n| 2 |\n\n1. one\n2. two\n   - child\n3. three\n\n- [ ] task\n',
    );
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.getByRole('button', { name: 'Markdown Studio' }).click();
    await answer(file);
    await view().getByRole('button', { name: 'Open…' }).click();
    const text = view().getByRole('textbox', { name: 'Markdown source' }),
      live = view().getByRole('document'),
      box = page.getByRole('dialog'),
      value = () => text.inputValue();
    /** Puts the cursor right behind some words, as a click would. */
    const to = async (words) => {
      await text.focus();
      await text.evaluate((f, w) => {
        const n = f.value.indexOf(w) + w.length;
        f.setSelectionRange(n, n);
      }, words);
      await page.waitForTimeout(50);
    };
    const paste = async (words) => {
      await page.evaluate((w) => navigator.clipboard.writeText(w), words);
      await page.keyboard.press('ControlOrMeta+v');
    };
    const act = async (name) => {
      await view().getByRole('button', { name: 'Table', exact: true }).click();
      await view().getByRole('menuitem', { name, exact: true }).click();
    };
    await live.locator('td', { hasText: '10' }).waitFor();
    await to('| b');
    await act('Sort rows, smallest first');
    await until(async () => /a +\|[^\n]*\n\| b/.test(await value()), 'whole rows are sorted');
    await to('| b');
    await act('Row below');
    await page.keyboard.type('new');
    await page.keyboard.press('Tab');
    await page.keyboard.type('7');
    await live.locator('td', { hasText: 'new' }).waitFor();
    assert.match(await value(), /\| new +\| +7 +\|/);
    await page.keyboard.press('ControlOrMeta+z');

    // Values from a spreadsheet are looked at first and stay what they are.
    await to('Text');
    await paste('Code\tPrice\tDate\n007\t€ 1.50\t01/02/2024\n=A1+1\t"two\nlines"\ta|b\n');
    await box.getByText('3 rows, 3 columns').waitFor();
    await shot('md-paste');
    await box.getByRole('button', { name: 'Paste the table' }).click();
    await live.locator('td', { hasText: '=A1+1' }).waitFor();
    assert.match(await value(), /\| 007 +\| € 1\.50 +\| 01\/02\/2024 \|/);
    assert.equal(await live.locator('td', { hasText: 'a|b' }).first().textContent(), 'a|b');
    await to('| 007');
    await act('Copy for a spreadsheet');
    await until(
      async () => (await page.evaluate(() => navigator.clipboard.readText())).includes('007\t€ 1.50\t01/02/2024'),
      'copied with tabs',
    );
    await to('Text');
    await paste('only words, not a table');
    await until(async () => (await value()).includes('Textonly words, not a table'), 'words are pasted as they are');

    // A broken table is mended only where it was chosen.
    await to('| 1 ');
    const before = await value();
    await act('Repair…');
    await box.getByRole('list', { name: 'Mistakes in the table' }).waitFor();
    await shot('md-repair');
    assert.equal(await value(), before, 'nothing changes before it is confirmed');
    await box.getByRole('button', { name: /^Repair (one place|\d+ places)$/ }).click();
    await until(async () => (await value()) !== before, 'repaired');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => (await value()) === before, 'one step takes the repair back');

    // Lists.
    await to('2. two');
    await page.keyboard.press('Alt+ArrowUp');
    await until(async () => (await value()).includes('1. two\n   - child\n2. one\n3. three'), 'an item moves with its children');
    await to('3. three');
    await page.keyboard.press('Enter');
    await page.keyboard.type('four');
    assert.match(await value(), /3\. three\n4\. four/);
    await page.keyboard.press('Tab');
    await until(async () => /3\. three\n   1\. four/.test(await value()), 'Tab moves the item in');
    await page.keyboard.press('Shift+Tab');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    assert.match(await value(), /4\. four\n\n/, 'an empty item ends the list');
    await page.keyboard.type('Behind');
    await live.locator('p', { hasText: /^Behind/ }).waitFor();
    assert.equal(await live.locator('li', { hasText: 'Behind' }).count(), 0, 'words behind a list are no part of it');
    for (let i = 0; i < 6; i++) await page.keyboard.press('Backspace');
    await to('| 007');
    await page.keyboard.press('Shift+Enter');
    await until(async () => (await value()).includes('007<br>'), 'a new line inside of the cell');
    await page.keyboard.press('ControlOrMeta+z');
    const rows = await value();
    await page.keyboard.press('Enter');
    assert.equal(await value(), rows, 'Enter goes down a row and breaks none');
    await to('[ ] task');
    await page.keyboard.press('ControlOrMeta+Enter');
    await until(async () => (await value()).includes('- [x] task'), 'ticked');
    await until(async () => (await view().locator('.line.near').count()) === 1, 'only the line with the cursor is marked');
    await shot('md-tables');
  },

  /** Finding with patterns, several cursors, blocks by a slash, links, pictures, checks and the switcher. */
  async studio({ studio, page, answer, home, view, shot, clip }) {
    const file = join(home, 'words.md');
    writeFileSync(
      file,
      '# Words\n\ncat 12, cat 7\n\n## Same\n\nSee [there](#nowhere) and ![gone](gone.png).\n\n## Same\n\n```js\nconst a = 1;\n```\n\ncat end\n',
    );
    await page.getByRole('button', { name: 'Markdown Studio' }).click();
    await answer(file);
    await view().getByRole('button', { name: 'Open…' }).click();
    const text = view().getByRole('textbox', { name: 'Markdown source' }),
      live = view().getByRole('document'),
      box = page.getByRole('dialog'),
      value = () => text.inputValue();
    await live.getByRole('heading', { name: 'Words' }).waitFor();
    await text.focus();
    await page.keyboard.press('ControlOrMeta+Home');

    await page.keyboard.press('ControlOrMeta+h');
    await page.keyboard.type('cat (\\d+)');
    await view().getByRole('button', { name: 'Regular expression' }).click();
    await view().getByText('1 of 2', { exact: true }).waitFor();
    await view().getByRole('textbox', { name: 'Replace with' }).fill('$1 dogs');
    await shot('md-find');
    await view().getByRole('button', { name: 'All…' }).click();
    await box.getByText('12 dogs').first().waitFor();
    await shot('md-replace');
    await box.getByRole('button', { name: 'Replace 2' }).click();
    await until(async () => (await value()).includes('12 dogs, 7 dogs'), 'both are replaced');
    await view().getByRole('textbox', { name: 'Find', exact: true }).fill('(');
    await view().locator('.finder .bad').waitFor();
    await page.keyboard.press('Escape');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => (await value()).includes('cat 12, cat 7'), 'one step takes all back');

    // Several cursors.
    await page.keyboard.press('ControlOrMeta+Home');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    for (let i = 0; i < 3; i++) await page.keyboard.press('ControlOrMeta+d');
    await page.keyboard.type('cow');
    await until(async () => /cow 12, cow 7[^]*cow end/.test(await value()), 'written at three places');
    await page.keyboard.press('Escape');

    // A slash in an empty line offers blocks.
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('\n/tab');
    await page.getByRole('option', { name: 'Table', exact: true }).waitFor();
    await shot('md-slash');
    await page.keyboard.press('Enter');
    await until(
      async () => (await value()).includes('| Heading | Heading |') && !(await value()).includes('/tab'),
      'a table is put in',
    );

    // A link with its dialog.
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('\n\n');
    await view().getByRole('button', { name: 'Link…', exact: true }).click();
    await box.getByRole('textbox', { name: 'Words' }).fill('up [there');
    await box.getByLabel('Or a heading in this document').selectOption('#words');
    await shot('md-link');
    await box.getByRole('button', { name: 'Insert' }).click();
    await live.getByRole('link', { name: 'up [there' }).waitFor();

    // Checks lead to the mistakes.
    await view().getByRole('tab', { name: 'Checks' }).click();
    await view().getByText('No place here has this name').waitFor();
    await shot('md-checks');
    await view()
      .getByRole('button', { name: /No place here has this name/ })
      .click();
    assert.equal(await text.evaluate((f) => f.value.slice(0, f.selectionStart).split('\n').length), 7);

    // A screenshot is kept beside the document only after a question.
    await clip(40, 30);
    await page.keyboard.press('ControlOrMeta+End');
    await text.evaluate((f) => {
      const data = new DataTransfer();
      data.items.add(new File([new Uint8Array(4)], 'image.png', { type: 'image/png' }));
      f.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
    });
    await box.getByLabel('Name').waitFor();
    assert.ok(!existsSync(join(home, 'assets')), 'nothing is written before the answer');
    await box.getByLabel('Name').fill('Blue Größe');
    await shot('md-screenshot');
    await box.getByRole('button', { name: 'Save and insert' }).click();
    await until(() => existsSync(join(home, 'assets')), 'the picture is kept');
    assert.equal(readdirSync(join(home, 'assets')).length, 1);
    await live.getByRole('img', { name: 'Blue Größe' }).waitFor();

    await page.keyboard.press('ControlOrMeta+Shift+o');
    await box.getByRole('combobox', { name: 'Name' }).fill('same');
    await shot('md-switch');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await until(
      async () => (await text.evaluate((f) => f.value.slice(0, f.selectionStart).split('\n').length)) === 9,
      'at the second one',
    );

    // What does nothing doesn't look as if it did, and what no export has is not shown.
    writeFileSync(
      join(home, 'idle.md'),
      '<div>One <svg><script>hidden()</script><text>hidden</text></svg><a href="javascript:x()">two</a></div>\n\nThree <svg><script>hidden()</script></svg>[four](javascript:x) [five](#one)\n',
    );
    await answer(join(home, 'idle.md'));
    await studio();
    await view().getByRole('button', { name: 'Open…' }).click();
    await live.getByText('Three').waitFor();
    assert.match(await live.textContent(), /^\s*One\s+two\s*Three four five\s*$/);
    assert.deepEqual(await live.getByRole('link').allTextContents(), ['five']);

    // Documents made to stop the page: marks without end in one line.
    for (const [name, words] of [
      ['refs.md', `[x]: http://a.example/${'y'.repeat(4000)}\n\n${'[x] '.repeat(60000)}\n`],
      ['bomb.md', '[a](<b'.repeat(60000)],
      ['marks.md', '*a* '.repeat(30000)],
    ]) {
      writeFileSync(join(home, name), words);
      await answer(join(home, name));
      // How long the page stood still, apart from the time the engine needs to read the file.
      await page.evaluate(() => {
        window.still = 0;
        let last = performance.now();
        clearInterval(window.beat);
        window.beat = setInterval(() => {
          window.still = Math.max(window.still, performance.now() - last);
          last = performance.now();
        }, 20);
      });
      await studio();
      await view().getByRole('button', { name: 'Open…' }).click();
      await live.locator('p.lengthy').first().waitFor({ timeout: 60000 });
      await page.waitForTimeout(200);
      const still = Math.round(await page.evaluate(() => window.still));
      console.log(`     ${name}: the page stood still for ${still} ms`);
      assert.ok(still < 3000, `${name} stops the page for ${still} ms`);
    }
    await live.getByText('Shown without its formatting, because it has too many parts.').waitFor();
  },

  /** Fences become drawings beside their source, mistakes lead to their line, and the PDF holds the same drawings. */
  async drawings({ page, answer, home, view, shot, told }) {
    const file = join(home, 'plans', 'plan.md'),
      out = join(home, 'made');
    mkdirSync(join(home, 'plans', 'data'), { recursive: true });
    mkdirSync(out);
    writeFileSync(join(home, 'plans', 'data', 'sales.csv'), 'month,sum\nMay,3\nJune,5\n');
    writeFileSync(join(home, 'plans', 'other.csv'), 'month,sum\nMay,3\nAugust,9\n');
    const chart = (name) =>
      `{"data":{"url":"${name}"},"mark":"bar","encoding":{"x":{"field":"month","type":"nominal"},"y":{"field":"sum","type":"quantitative"}}}`;
    writeFileSync(
      file,
      `# Plan\n\n> \`\`\`mermaid {caption="The way of a letter"}\n> flowchart LR\n>   A[Letter] --> B[Desk]\n> \`\`\`\n\n\`\`\`vega-lite\n${chart('data/sales.csv')}\n\`\`\`\n\n\`\`\`d2\na -> b\n\`\`\`\n\nThe end.\n`,
    );
    await page.getByRole('button', { name: 'Markdown Studio' }).click();
    await answer(file);
    await view().getByRole('button', { name: 'Open…' }).click();
    const text = view().getByRole('textbox', { name: 'Markdown source' }),
      live = view().getByRole('document'),
      value = () => text.inputValue(),
      letter = live.locator('.drawn').first(),
      bars = live.locator('.drawn').nth(1),
      d2 = live.locator('.drawn').nth(2),
      loaded = (d) => d.locator('.sheet img').evaluate((i) => i.decode().then(() => i.naturalWidth > 50));
    await letter.locator('.sheet img').waitFor();
    assert.ok(await loaded(letter), 'the drawing can be seen');
    await letter.getByText('The way of a letter').waitFor();
    assert.equal(await letter.locator('pre').isVisible(), false, 'the source stands on the other side alone');
    await d2.getByText('d2, shown as its source').waitFor();

    // Files are read only after their folder was allowed.
    await bars.getByText(/sales\.csv is used after you allow its folder/).waitFor();
    assert.equal(await bars.locator('.sheet').count(), 0);
    await answer(join(home, 'plans'));
    await bars.getByRole('button', { name: 'Allow…' }).click();
    await bars.locator('.sheet img').waitFor();
    await bars.getByRole('button', { name: 'Show the numbers' }).click();
    await bars.getByRole('cell', { name: 'June' }).waitFor();
    await shot('md-drawings');

    // A mistake keeps the last drawing, marked as old, and leads to its line.
    await text.evaluate((f) => {
      f.focus();
      const at = f.value.indexOf(' --> B[Desk]') + 12;
      f.setSelectionRange(at, at);
    });
    await page.keyboard.type(' -->');
    await letter.getByText(/last drawing without a mistake/).waitFor();
    await letter.locator('.sheet.stale img').waitFor();
    assert.equal(await letter.getByRole('button', { name: /^Save this drawing/ }).count(), 0, 'an old one isn’t saved');
    await shot('md-drawing-wrong');
    assert.match(await letter.getByRole('alert').textContent(), /^Line 5, column \d+: /, 'the line of the document');
    await page.keyboard.press('ControlOrMeta+Home');
    await page.keyboard.press('Enter');
    await letter.getByText(/^Line 6, column/).waitFor();
    await page.keyboard.press('ControlOrMeta+z');
    await letter.getByText(/^Line 5, column/).waitFor();
    await letter.getByRole('alert').click();
    const line = () => text.evaluate((f) => f.value.slice(0, f.selectionStart).split('\n').length);
    await until(async () => (await line()) === 5, 'the mistake leads to its line');

    // Before the PDF is saved, a person decides about it.
    const mode = (name) => view().getByRole('radio', { name, exact: true }).click();
    await mode('Print preview');
    const pdf = view().getByRole('button', { name: 'Save as PDF…' }),
      ask = page.getByRole('dialog', { name: 'A drawing has a mistake' });
    await until(() => pdf.isEnabled(), 'the pages are laid out', 60000);
    await pdf.click();
    await ask.waitFor();
    await shot('md-drawing-ask');
    await ask.getByRole('button', { name: 'Cancel' }).click();
    await ask.waitFor({ state: 'hidden' });
    await pdf.click();
    const kept = join(out, 'kept.pdf');
    await answer(kept);
    await ask.getByRole('button', { name: 'Save with the source' }).click();
    await until(() => existsSync(kept), 'the PDF with the source is saved');
    assert.match(execFileSync('pdftotext', ['-layout', kept, '-']).toString(), /-->/);
    await pdf.click();
    await ask.getByRole('button', { name: 'Fix it' }).click();
    await until(async () => (await line()) === 5, 'back at the line of the mistake');
    await page.keyboard.press('ControlOrMeta+z');
    await until(async () => !/Desk\] -->/.test(await value()), 'the mistake is gone');
    await letter.locator('.sheet:not(.stale) img').waitFor();

    // One drawing as a file, and its source.
    for (const [kind, start] of [
      ['SVG', '<svg'],
      ['PNG', '\x89PNG'],
      ['PDF', '%PDF'],
    ]) {
      const to = join(out, `letter.${kind.toLowerCase()}`);
      await answer(to);
      await letter.hover();
      await letter.getByRole('button', { name: `Save this drawing as ${kind}…` }).click();
      await until(() => existsSync(to), `${kind} is saved`);
      assert.ok(readFileSync(to).toString('latin1').startsWith(start), kind);
    }
    await letter.hover();
    await Promise.all([told('Source copied'), letter.getByRole('button', { name: 'Copy the source of this drawing' }).click()]);

    // A file that is gone is chosen again.
    renameSync(join(home, 'plans', 'data', 'sales.csv'), join(home, 'plans', 'data', 'away.csv'));
    await text.evaluate((f) => {
      f.focus();
      const at = f.value.indexOf('"bar"') + 1;
      f.setSelectionRange(at, at + 3);
    });
    await page.keyboard.type('line');
    await bars.getByText(/data\/sales\.csv wasn’t found/).waitFor();
    await answer(join(home, 'plans', 'other.csv'));
    await bars.getByRole('button', { name: 'Choose a file…' }).click();
    await until(async () => (await value()).includes('"url":"other.csv"'), 'the source names the other file');
    await bars.locator('.sheet:not(.stale) img').waitFor();

    // An example is looked at and put in, also with the keyboard alone.
    await text.focus();
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type('\n/drawing…');
    await page.keyboard.press('Enter');
    const example = page.getByRole('dialog', { name: 'Insert a drawing' });
    await example.locator('.sheet img').waitFor();
    await example.getByRole('combobox', { name: /Example/ }).selectOption({ label: 'Gantt plan' });
    await example.getByRole('img', { name: /Move to the new office/ }).waitFor();
    await shot('md-drawing-examples');
    await example.getByRole('button', { name: 'Insert', exact: true }).click();
    await until(async () => /```mermaid\ngantt/.test(await value()), 'the example is in the document');

    // The finished PDF holds the drawings as lines and words, and no source but the one that can't be drawn.
    await mode('Print preview');
    await page.waitForTimeout(1200);
    await until(() => pdf.isEnabled(), 'the pages are laid out again', 60000);
    const whole = join(out, 'plan.pdf');
    await answer(whole);
    await pdf.click();
    await until(() => existsSync(whole), 'the PDF is saved');
    const words = execFileSync('pdftotext', ['-layout', whole, '-']).toString();
    for (const w of [/Letter/, /Desk/, /The way of a letter/, /August/, /d2/]) assert.match(words, w);
    assert.doesNotMatch(words, /flowchart|vega-lite|encoding|gantt/i);
    const pictures = execFileSync('pdfimages', ['-list', whole]).toString().trim().split('\n');
    assert.equal(pictures.length, 2, 'drawings are lines and words, not pictures');
    await shot('md-drawings-print');
    await page.setViewportSize({ width: 900, height: 600 });
    await mode('Read');
    await letter.locator('.sheet img').waitFor();
    await reachable(page, 'the smallest window');
    await shot('md-drawings-small');
  },

  /** A new document from a template, a folder of documents with links between them, pictures, sections and the look. */
  async papers({ studio, page, answer, home, view, shot, fx, told }) {
    const text = view().getByRole('textbox', { name: 'Markdown source' }),
      live = view().getByRole('document'),
      value = () => text.inputValue(),
      line = () => text.evaluate((f) => f.value.slice(0, f.selectionStart).split('\n').length);
    await studio();
    await view()
      .getByRole('button', { name: /^Meeting notes/ })
      .click();
    await live.locator('h1').waitFor();
    const file = join(home, 'notes', 'meeting.md');
    mkdirSync(join(home, 'notes', 'pictures'), { recursive: true });
    await answer(file);
    await Promise.all([told('Saved'), page.keyboard.press('ControlOrMeta+s')]);
    assert.equal(readFileSync(file, 'utf8'), await value());
    await page.getByRole('button', { name: 'Close meeting.md' }).click();

    writeFileSync(join(home, 'notes', 'pictures', 'hills.jpg'), readFileSync(join(fx, 'hills.jpg')));
    writeFileSync(join(home, 'notes', 'second.md'), '# Second\n\nWords.\n');
    writeFileSync(
      join(home, 'notes', 'first.md'),
      '# First\n\n[to the second](second.md)\n\n![Hills](lost.jpg)\n\n## A\n\na\n\n### Inner\n\ni\n\n## B\n\nb\n',
    );
    await studio();
    await view()
      .getByRole('button', { name: /^meeting\.md/ })
      .waitFor();
    await answer(join(home, 'notes', 'first.md'));
    await view().getByRole('button', { name: 'Open…' }).click();
    await live.getByRole('heading', { name: 'First' }).waitFor();
    // The folder was chosen for its documents. Pictures in it are asked for on their own.
    const allow = live.getByRole('button', { name: 'Allow…' });
    await allow
      .or(live.getByText(/wasn’t found/))
      .first()
      .waitFor();
    if (await allow.isVisible()) {
      await answer(join(home, 'notes'));
      await allow.click();
    }
    await live.getByText(/wasn’t found/).waitFor();
    await page.waitForTimeout(300);
    assert.equal(await view().locator('.source').evaluate((e) => e.scrollTop), 0, 'the source stays where it was');
    await shot('md-missing');
    await answer(join(home, 'notes', 'pictures', 'hills.jpg'));
    await live.getByRole('button', { name: 'Relink…' }).click();
    await until(async () => (await value()).includes('![Hills](pictures/hills.jpg)'), 'linked anew');
    await live.getByRole('img', { name: 'Hills' }).waitFor();

    // Sections move with what is in them, by keyboard too.
    const outline = view().getByRole('list', { name: 'Outline' });
    await outline.getByRole('button', { name: 'A', exact: true }).focus();
    const calm = await value();
    await page.keyboard.press('Alt+ArrowDown');
    await until(async () => /## B\n\nb\n\n## A\n\na\n\n### Inner\n\ni/.test(await value()), 'the section moved');
    // At once, before the outline can have been renewed: the same section goes back.
    await page.keyboard.press('Alt+ArrowUp');
    await until(async () => (await value()) === calm, 'and moved back');
    for (const k of ['Alt+ArrowDown', 'Alt+ArrowUp', 'Alt+ArrowDown', 'Alt+ArrowUp']) await page.keyboard.press(k);
    await page.waitForTimeout(500);
    assert.equal(await value(), calm, 'quick keys move the same section');

    await until(async () => (await outline.locator('.name').allTextContents()).at(-1).trim() === 'B', 'the outline follows');

    // Going to a place, back and forward.
    await outline.getByRole('button', { name: 'B', exact: true }).click();
    assert.equal(await line(), 15);
    await outline.getByRole('button', { name: 'A', exact: true }).click();
    await page.keyboard.press('Alt+ArrowLeft');
    await until(async () => (await line()) === 15, 'back');
    await page.keyboard.press('Alt+ArrowRight');
    await until(async () => (await line()) === 7, 'and forward');

    // Folding hides lines and never changes the text.
    const before = await value(),
      lines = view().locator('.source .line');
    const many = await lines.count();
    await page.keyboard.press('ControlOrMeta+Shift+m');
    await until(async () => (await lines.count()) < many, 'the section is folded');
    await shot('md-folded');
    await page.keyboard.press('ControlOrMeta+Shift+m');
    await until(async () => (await lines.count()) === many, 'and opened');
    assert.equal(await value(), before);

    // A formatting command and the palette, which knows the actions of this tab.
    await page.keyboard.press('ControlOrMeta+k');
    await page.keyboard.type('list of contents');
    await page.waitForTimeout(200);
    await page.keyboard.press('Enter');
    await until(async () => (await value()).includes('<!-- contents -->'), 'contents were put in');
    await page.keyboard.press('ControlOrMeta+z');

    // The look is remembered.
    await view().getByRole('button', { name: 'How it looks' }).click();
    await view()
      .locator('.look')
      .getByText('Dim other paragraphs', { exact: true })
      .click();
    await shot('md-look');
    await until(async () => (await view().locator('.source.focusing').count()) === 1, 'other paragraphs are dimmed');
    await view().getByRole('button', { name: 'Only the text' }).click();
    await until(async () => !(await view().getByRole('button', { name: 'Save', exact: true }).isVisible()), 'only the text');
    await shot('md-quiet');
    await page.keyboard.press('Escape');
    await view().getByRole('button', { name: 'Save', exact: true }).waitFor();
    // Also when somebody goes back before the window has become large.
    await view().getByRole('button', { name: 'How it looks' }).click();
    await view().getByRole('button', { name: 'Only the text' }).click();
    await page.keyboard.press('Escape');
    await view().getByRole('button', { name: 'Save', exact: true }).waitFor();
    await page.waitForTimeout(500);
    assert.equal(await page.evaluate(() => document.fullscreenElement), null, 'the window is as it was');

    // Another document starts on a page of its own, which is there once.
    await studio();
    await view().getByRole('heading', { name: 'Markdown Studio' }).waitFor();
    await studio();
    assert.equal(await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to Markdown Studio' }).count(), 1);
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to first.md' }).click();

    // A link leads to the document beside this one.
    await live.getByRole('link', { name: 'to the second' }).click();
    await live.getByRole('heading', { name: 'Second' }).waitFor();
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to second.md' }).waitFor();
    assert.equal(await view().locator('.source.focusing').count(), 1, 'the look holds for every document');

    // The pages, their settings, and the document in other formats.
    const report = join(home, 'notes', 'report.md'),
      pages = () => view().getByText(/^(One page|\d+ pages)$/);
    writeFileSync(
      report,
      '---\ntitle: Harvest\nauthor: Ada\n---\n# Fields\n\nWords.\n\n![Hills](pictures/hills.jpg)\n\n```mermaid\nflowchart LR\n A[Seed] --> B[Corn]\n```\n\n## Barns\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n',
    );
    const before2 = digest(report);
    await studio();
    await answer(report);
    await view().getByRole('button', { name: 'Open…' }).click();
    await live.getByRole('heading', { name: 'Fields' }).waitFor();
    await allow
      .or(live.getByRole('img', { name: 'Hills' }))
      .first()
      .waitFor();
    if (await allow.isVisible()) {
      await answer(join(home, 'notes'));
      await allow.click();
    }
    await live.getByRole('img', { name: 'Hills' }).waitFor();
    await view().getByRole('radio', { name: 'Print preview', exact: true }).click();
    const pdf = view().getByRole('button', { name: 'Save as PDF…' });
    await until(() => pdf.isEnabled(), 'the pages are laid out', 600);
    await view().getByLabel('Template').selectOption({ label: 'Report' });
    await view()
      .getByText(/^3 pages$/)
      .waitFor({ timeout: 60000 });
    await view().getByRole('button', { name: 'Page settings' }).click();
    const panel = view().getByRole('complementary', { name: 'Page settings' });
    assert.equal(await panel.getByLabel('Header', { exact: true }).inputValue(), '{title}||{section}');
    await panel.getByLabel('Header', { exact: true }).fill('{title}|from the farm|');
    writeFileSync(join(home, 'notes', 'own.css'), 'h1 { color: #aa0000; position: fixed }');
    await answer(join(home, 'notes', 'own.css'));
    await panel.getByRole('button', { name: 'Choose a .css file…' }).click();
    await view()
      .getByText(/Parts of the style file were not used/)
      .waitFor({ timeout: 60000 });
    await panel.getByRole('button', { name: 'Save these settings…' }).click();
    await page.getByLabel('Name', { exact: true }).fill('Farm');
    await Promise.all([
      told('Settings saved'),
      page.getByRole('dialog').getByRole('button', { name: 'Save', exact: true }).click(),
    ]);
    await until(() => pdf.isEnabled(), 'laid out again', 600);
    await view().locator('.sheets canvas').first().waitFor();
    await shot('md-pages');

    // A taller picture takes its place behind the application's back: the old pages aren't saved, new ones are made.
    const kept = join(home, 'harvest.pdf'),
      picture = join(home, 'notes', 'pictures', 'hills.jpg');
    writeFileSync(picture, readFileSync(join(fx, 'portrait.jpg')));
    await answer(kept);
    await Promise.all([told('Not saved'), pdf.click()]);
    assert.ok(!existsSync(kept));
    await until(() => pdf.isEnabled(), 'made again', 600);
    await answer(kept);
    await pdf.click();
    await until(() => existsSync(kept), 'the present pages are saved');
    const words = execFileSync('pdftotext', ['-layout', kept, '-']).toString();
    for (const w of [/Harvest/, /Ada/, /from the farm/, /5 ?\/ ?5/, /Barns/, /Corn/]) assert.match(words, w);
    assert.doesNotMatch(words, /-->/);

    // The printer gets the same file through the dialog that every PDF uses.
    await view().getByRole('button', { name: 'Print…' }).click();
    const paper = page.getByRole('dialog', { name: /Print/ });
    await paper.locator('canvas').first().waitFor({ timeout: 60000 });
    await shot('md-printing');
    await page.keyboard.press('Escape');
    await paper.waitFor({ state: 'hidden' });

    // Other formats say what they lose before anything is saved.
    await view().getByRole('button', { name: 'Other formats…' }).click();
    const other = page.getByRole('dialog', { name: 'Save in another format' }),
      keep = other.getByRole('button', { name: 'Save…' });
    for (const [label, name, loss, start] of [
      ['Word document (.docx)', 'harvest.docx', /Lines and pages can end elsewhere/, 'PK'],
      ['Web page in one file', 'harvest.html', /A web page has no pages/, '<!DOCTYPE html>'],
      ['Markdown with its files', 'harvest.zip', /Only the source and its files leave/, 'PK'],
      ['Drawings as SVG files', 'harvest.svg', /Only drawings leave/, '<svg'],
    ]) {
      if (!(await other.isVisible())) await view().getByRole('button', { name: 'Other formats…' }).click();
      await other.getByLabel('Format').selectOption({ label });
      await other.getByText(loss).waitFor();
      await until(() => keep.isEnabled(), `${name} is made`, 600);
      if (name.endsWith('docx')) await shot('md-formats');
      if (name === 'harvest.zip') await other.getByText(/Included in the ZIP: .*hills.jpg/).waitFor();
      await answer(join(home, name));
      await keep.click();
      await other.waitFor({ state: 'hidden' });
      assert.ok(readFileSync(join(home, name)).toString('latin1').startsWith(start), name);
    }
    const entries = execFileSync('unzip', ['-Z1', join(home, 'harvest.zip')]).toString().trim().split(/\r?\n/);
    const hills = entries.find((n) => n.endsWith('hills.jpg'));
    assert.ok(hills);
    assert.deepEqual(execFileSync('unzip', ['-p', join(home, 'harvest.zip'), hills]), readFileSync(picture));
    const web = readFileSync(join(home, 'harvest.html'), 'utf8');
    assert.doesNotMatch(web, /<script|https?:\/\/(?!www\.w3\.org)/);
    await view().getByRole('button', { name: 'Other formats…' }).click();
    await other.getByLabel('Format').selectOption({ label: 'Pages as PNG pictures' });
    await other.getByText('5 files for a folder').waitFor({ timeout: 60000 });
    mkdirSync(join(home, 'sheets'));
    await answer(join(home, 'sheets'));
    await Promise.all([told('5 files saved'), keep.click()]);
    assert.equal(readdirSync(join(home, 'sheets')).filter((f) => f.endsWith('.png')).length, 5);
    assert.equal(digest(report), before2, 'the document stays as it was');
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(300);
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await reachable(page, 'the smallest window');
    await shot('md-pages-small');
    await page.setViewportSize({ width: 1280, height: 800 });

    // What reaches over a margin leads to its page and to its line.
    const over = join(home, 'notes', 'over.md');
    writeFileSync(over, `# Wide\n\n${'words\n\n'.repeat(60)}<div style="margin-left:-60px">\n\nsticks out\n\n</div>\n`);
    await studio();
    await answer(over);
    await view().getByRole('button', { name: 'Open…' }).click();
    await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to over.md' }).waitFor();
    await view().getByRole('radio', { name: 'Print preview', exact: true }).click();
    const list = view().getByRole('group', { name: 'Over the margin' });
    await list.waitFor({ timeout: 60000 });
    await list.getByRole('button', { name: 'page 3' }).click();
    const third = view().locator('.sheets .sheet').nth(2);
    await until(
      async () =>
        Math.abs((await third.boundingBox()).y - (await view().locator('.sheets').boundingBox()).y) < 60 ||
        (await view()
          .locator('.sheets')
          .evaluate((e) => e.scrollTop > 0 && e.scrollTop + e.clientHeight >= e.scrollHeight - 2)),
      'the page is shown',
    );
    await page.waitForTimeout(900);
    await shot('md-over');
    await list.getByRole('button', { name: 'line 125' }).click();
    await until(async () => (await line()) === 125, 'and the line');

    // Selected text as a picture of its own.
    await text.evaluate((f) => {
      f.focus();
      f.setSelectionRange(2, 6);
      f.dispatchEvent(new Event('select'));
    });
    await view().getByText('4 letters selected').waitFor();
    for (const [label, name, start] of [
      ['PNG picture', 'wide.png', '\x89PNG'],
      ['JPEG picture', 'wide.jpg', '\xff\xd8'],
    ]) {
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type('selection as a picture');
      await page.waitForTimeout(200);
      await page.keyboard.press('Enter');
      const ask = page.getByRole('dialog', { name: 'Save the selection as a picture' });
      await ask.getByLabel('Format').selectOption({ label });
      await until(() => ask.getByRole('button', { name: 'Save…' }).isEnabled(), 'the picture is made', 600);
      if (name.endsWith('png')) await shot('md-selection');
      await answer(join(home, name));
      await ask.getByRole('button', { name: 'Save…' }).click();
      await ask.waitFor({ state: 'hidden' });
      const b = readFileSync(join(home, name));
      assert.ok(b.toString('latin1').startsWith(start), name);
      if (name.endsWith('png')) assert.ok(b.readUInt32BE(16) < 300 && b.readUInt32BE(20) < 200, 'only as large as the words');
    }
  },

  /** Sheets from a simulated scanner: single sheet, pile with backs, empty pages, stop, and a PDF. */
  async device({ page, shot, tool, press, saveAs, view, crash }) {
    await tool('Scan from a device');
    if (!simulated) {
      await view()
        .getByText(/SANE scanner software|isn’t available on this system/)
        .waitFor({ timeout: 30000 });
      return skip('only the unavailable message was checked because SANE is not installed');
    }
    const pages = view().getByRole('list', { name: 'Scanned pages' }).getByRole('listitem');
    await view().getByLabel('Resolution').selectOption('75');
    await view().getByLabel('Paper size').selectOption('a5');
    await press('Scan');
    await until(async () => (await pages.count()) === 1, 'the first page');
    await view().getByText('Looks empty').waitFor();
    await press('Scan page 1 again');
    await view().getByRole('button', { name: 'Scan page 1 again', exact: true }).last().click();
    await view().getByRole('button', { name: 'Scan more' }).waitFor({ timeout: 20000 });
    assert.equal(await pages.count(), 1, 'a page scanned again takes the place of the old one');
    await view().getByLabel('Paper source').selectOption({ label: 'Feeder' });
    await press('Scan more');
    await view().getByRole('button', { name: 'Scan the backs' }).waitFor({ timeout: 30000 });
    assert.equal(await pages.count(), 11);
    await page.waitForTimeout(800);
    await shot('device');
    await press('Scan the backs');
    await until(async () => (await pages.count()) === 21, 'the backs');
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(500);
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await shot('device-small');
    await view().getByLabel('Resolution').selectOption('1200');
    await press('Scan more');
    await view().getByRole('button', { name: 'Stop scanning' }).click();
    await view().getByText('The scan was stopped').waitFor();
    const n = await pages.count();
    await view().getByRole('button', { name: 'Remove page 1', exact: true }).click();
    assert.equal(await pages.count(), n - 1);
    await press('Create PDF');
    const f = await saveAs('Scan.pdf');
    assert.match(execFileSync('pdfinfo', [f]).toString(), new RegExp(`Pages:\\s+${n - 1}\\b`));
    await crash();
    const recover = page.getByRole('button', { name: /^Open Scanned page [0-9]+[.]png with its changes$/ });
    await recover.first().waitFor();
    assert.ok((await recover.count()) >= n, 'interrupted scans remain available without running the scanner');
    await recover.first().click();
    await view().locator('canvas').first().waitFor();
    assert.equal(await page.getByRole('button', { name: 'Stop scanning' }).count(), 0);
  },

  /** Profiles of scanning: a preview with marked parts, cleaning that can be taken back, an ID card, receipts, a book. */
  async profiles({ page, shot, tool, press, saveAs, view }) {
    if (!simulated) return skip('not run, because SANE is not installed');
    await tool('Scan from a device');
    const pages = view().getByRole('list', { name: 'Scanned pages' }).getByRole('listitem'),
      look = page.getByRole('dialog'),
      many = (n) => until(async () => (await pages.count()) === n, `${n} pages`);
    await view().getByLabel('Resolution').selectOption('100');
    await view().getByLabel('Paper size').selectOption('a5');

    // Two parts of the glass, marked on a quick preview and moved with the keyboard.
    await press('Quick preview…');
    await look.getByRole('button', { name: 'Add a part' }).click();
    await look.getByRole('button', { name: 'Add a part' }).click();
    await look.getByRole('button', { name: 'Bottom right corner of part 2' }).focus();
    await page.keyboard.press('Shift+ArrowRight');
    await page.waitForTimeout(400);
    await shot('scan-parts');
    await look.getByRole('button', { name: 'Scan 2 parts' }).click();
    await many(2);

    // Cleaning works on copies. The scan returns, and so does a page that was removed.
    await view().getByText('Clean up', { exact: true }).click();
    await view().getByRole('combobox', { name: 'Paper', exact: true }).selectOption('grey');
    await press('Clean up 2 pages');
    await until(async () => (await view().getByText('Changed').count()) === 2, 'both pages are cleaned');
    await press('Look at page 1');
    await look.getByRole('button', { name: 'Right', exact: true }).click();
    await look.getByRole('button', { name: 'Show the scan before' }).click();
    await page.waitForTimeout(400);
    await shot('scan-look');
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(400);
    const end = await look.getByRole('button', { name: 'Done' }).boundingBox();
    assert.ok(end.y + end.height <= 600 && end.x + end.width <= 900, 'the dialog fits');
    await shot('scan-look-small');
    await page.setViewportSize({ width: 1280, height: 800 });
    await look.getByRole('button', { name: 'Use the original scan' }).click();
    await look.getByRole('button', { name: 'Show the scan before' }).waitFor({ state: 'detached' });
    await look.getByRole('button', { name: 'Bring back the whole scan' }).click();
    await look.getByRole('button', { name: 'Done' }).click();
    await many(1);
    await press('Remove page 1');
    await press('Bring back 1 removed page');
    await many(1);
    await press('Scan page 1 again');
    await view().getByRole('button', { name: 'Scan page 1 again', exact: true }).last().click();
    await view().getByRole('button', { name: 'Scan more' }).waitFor({ timeout: 20000 });
    await press('Look at page 1');
    await look.getByRole('button', { name: 'Bring back the earlier scan' }).click();
    await look.getByRole('button', { name: 'Done' }).click();
    await press('Remove page 1');

    // Both sides of a card on one page.
    await view().getByLabel('What you scan').selectOption({ label: 'ID card, both sides' });
    await press('Scan the front');
    await many(1);
    await view().getByText('The edges of the card were not found').waitFor();
    await press('Scan the other side');
    await many(2);
    await view().getByRole('combobox', { name: 'Page', exact: true }).selectOption('letter');
    await press('Create PDF');
    const card = execFileSync('pdfinfo', [await saveAs('card.pdf')]).toString();
    assert.match(card, /Pages:\s+1\b/);
    assert.match(card, /612 x 792/);
    await press('Change settings');

    // Receipts become files of their own, under names that can be changed first.
    await view().getByLabel('What you scan').selectOption({ label: 'Receipts, a file for each' });
    await view().getByLabel('Name of receipt 1').fill('Bakery 4.20');
    assert.match(await view().getByLabel('Name of receipt 2').inputValue(), /^Receipt \d{4}-\d\d-\d\d 002$/);
    await shot('scan-receipts');
    // A name stays with its receipt when the order changes.
    await press('Move page 1 forward');
    assert.equal(await view().getByLabel('Name of receipt 2').inputValue(), 'Bakery 4.20');
    await press('Create 2 PDFs');
    await view().getByTitle('Bakery 4.20.pdf', { exact: true }).waitFor({ timeout: 60000 });
    await view()
      .getByTitle(/^Receipt .* 002\.pdf$/)
      .waitFor();
    await press('Change settings');

    // A book: scan after scan, two pages each, until somebody stops it.
    await view().getByLabel('What you scan').selectOption({ label: 'Book, page after page' });
    await view().getByLabel('Time to turn the page').fill('2');
    await press('Start timed scan');
    await view()
      .getByText(/Next scan in/)
      .waitFor({ timeout: 20000 });
    await press('Scan now');
    await until(async () => (await pages.count()) >= 6, 'two spreads');
    await view()
      .getByText(/Next scan in/)
      .waitFor({ timeout: 20000 });
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(300);
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await shot('scan-book-small');
    await press('Stop scanning');
    await view().getByRole('button', { name: 'Start timed scan' }).waitFor();
    assert.equal((await pages.count()) % 2, 0, 'every spread became two pages');
  },

  /** A pile whose fronts and backs jam: nothing is lost, and the pages end in order. */
  async jam({ page, shot, tool, press, view }) {
    if (!simulated) return skip('not run, because SANE is not installed');
    await tool('Scan from a device');
    const pages = view().getByRole('list', { name: 'Scanned pages' }).getByRole('listitem');
    await view().getByLabel('Resolution').selectOption('600');
    await view().getByLabel('Paper size').selectOption('a5');
    await view().getByLabel('Paper source').selectOption({ label: 'Feeder' });
    // Stopping ends a pile early in the same way as a jam does.
    await press('Scan');
    await until(async () => (await pages.count()) >= 1, 'a first page', 300);
    await press('Stop scanning');
    await view().getByText('The scan was stopped').waitFor();
    const some = await pages.count();
    assert.ok(some < 10);
    await view().getByLabel('Resolution').selectOption('75');
    await press('Scan more');
    await until(async () => (await pages.count()) === some + 10, 'the remaining sheets', 300);
    await view()
      .getByText(new RegExp(`Take the ${some + 10} sheets out`))
      .waitFor();
    await press('Scan the backs');
    await view()
      .getByText(new RegExp(`10 of ${some + 10} backs arrived`))
      .waitFor({ timeout: 30000 });
    assert.match(await view().locator('.backs').textContent(), new RegExp(`pages ${2 * (some + 10)}, ${2 * (some + 9)}, `));
    await view().getByLabel('Sheets without a back').fill('1');
    await shot('scan-backs');
    await press('Sort the backs in now');
    await view().getByText('This side is missing').first().waitFor();
    // Said beforehand, one missing back is no surprise; more than one is.
    assert.equal(await view().getByText('Check the order of the pages').count(), some > 1 ? 1 : 0);
    assert.equal(await pages.count(), 2 * (some + 10));
    assert.match(await pages.nth(1).textContent(), /This side is missing/);
    assert.doesNotMatch(await pages.nth(3).textContent(), /This side is missing/);
    await view()
      .getByText(new RegExp(`${some} missing sides? will be left out`))
      .waitFor();
    await page.setViewportSize({ width: 900, height: 600 });
    await page.waitForTimeout(500);
    assert.ok((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0);
    await shot('scan-missing-small');
  },

  /** Nothing is cut off at the smallest supported window, and the keyboard reaches the main actions. */
  async clips({ page, tool, choose, answer, view, press, saveAs, shot, out, home }) {
    const dir = systemDirs.find((d) => ['ffmpeg', 'ffprobe'].every((name) => existsSync(join(d, name))));
    if (!dir) return skip('install ffmpeg and ffprobe');
    const system = (name, args) => execFileSync(join(dir, name), ['-v', 'error', ...args], { encoding: 'utf8' });
    const file = (n) => join(home, n);
    const picture = (s, more = '') => ['-f', 'lavfi', '-i', `testsrc2=s=640x360:r=25:d=${s}${more}`];
    const tone = (s, hz) => ['-f', 'lavfi', '-i', `sine=${hz}:d=${s}`];
    writeFileSync(file('words.srt'), '1\n00:00:01,000 --> 00:00:06,000\nA line to read\n');
    system('ffmpeg', [
      ...picture(12),
      ...tone(12, 300),
      ...tone(12, 700),
      '-map',
      '0',
      '-map',
      '1',
      '-map',
      '2',
      '-c:v',
      'libx264',
      '-pix_fmt',
      'yuv420p',
      '-c:a',
      'aac',
      '-metadata:s:a:1',
      'language=deu',
      file('trip.mkv'),
    ]);
    system('ffmpeg', [
      ...picture(4, ',hue=h=90'),
      ...tone(4, 500),
      '-c:v',
      'libx264',
      '-pix_fmt',
      'yuv420p',
      '-c:a',
      'aac',
      file('more.mp4'),
    ]);
    system('ffmpeg', [...tone(3, 900), file('song.wav')]);
    const facts = (f) => JSON.parse(system('ffprobe', ['-of', 'json', '-show_streams', '-show_format', '-show_chapters', f]));
    const kinds = (f, kind) => facts(f).streams.filter((s) => s.codec_type === kind);
    const length = (f) => Number(facts(f).format.duration);
    const pick = async (name, file) => {
      await answer(file);
      await view().locator('.field', { hasText: name }).getByRole('button').click();
    };

    await tool('Convert and compress video');
    await choose(file('trip.mkv'));
    const plan = view().getByRole('region', { name: 'What happens to each track' });
    await plan.getByText('Sound · German, AAC, mono').waitFor();
    await plan.getByText('converted to AAC').or(plan.getByText('encoded again as AAC')).first().waitFor();
    await view().locator('.film img[src^="data:"]').nth(11).waitFor({ state: 'attached' });
    await view().locator('canvas.loud').waitFor();
    // Two parts are taken out by typing exact times.
    for (const [a, b] of [
      ['0:02', '0:04.5'],
      ['8', '9.5'],
    ]) {
      await view().getByRole('textbox', { name: 'End time' }).fill(b);
      await view().getByRole('textbox', { name: 'End time' }).press('Enter');
      await view().getByRole('textbox', { name: 'Start time' }).fill(a);
      await view().getByRole('textbox', { name: 'Start time' }).press('Enter');
      await press('Remove this range');
    }
    await view().getByRole('button', { name: 'Keep 0:08.00 to 0:09.50' }).waitFor();
    await view().getByText('0:08.02', { exact: true }).waitFor();
    await view().getByRole('combobox', { name: 'Save as' }).selectOption('webm');
    await press('Try 5 seconds');
    await view()
      .getByText(/About \d/)
      .waitFor({ timeout: 60000 });
    await page.waitForTimeout(400);
    await shot('clips-convert');
    await page.setViewportSize({ width: 900, height: 600 });
    await shot('clips-small');
    await page.setViewportSize({ width: 1280, height: 800 });
    await press('Process video');
    const cut = await saveAs('trip.webm');
    assert.ok(Math.abs(length(cut) - 8) < 0.1, `${length(cut)} s`);
    assert.equal(kinds(cut, 'audio').length, 2);

    // The page can't play every format, and gets a light copy of such a file.
    system('ffmpeg', ['-i', file('trip.mkv'), '-c:v', 'mpeg4', '-c:a', 'libmp3lame', file('old.avi')]);
    await tool('Repair video or audio');
    await choose(file('old.avi'));
    await press('Prepare a preview');
    await view().getByText('A light copy is shown').waitFor({ timeout: 60000 });
    await view().locator('video').waitFor();
    await shot('clips-light');
    await press('Repair');
    await saveAs('old.mp4');

    await tool('Split video');
    await choose(file('trip.mkv'));
    await view().getByRole('combobox', { name: 'Divide' }).selectOption('count');
    await view().getByRole('textbox', { name: 'Number of parts' }).fill('3');
    await view().getByRole('combobox', { name: 'Quality' }).selectOption('small');
    await shot('clips-split');
    await press('Split');
    await view().getByText('Ready to save').waitFor({ timeout: 60000 });
    await answer(out);
    await view()
      .getByRole('button', { name: /^Save (all|\d+)/ })
      .click();
    await view().getByText('3 files saved').waitFor();
    const parts = readdirSync(out).filter((n) => /^trip-0\d\.mp4$/.test(n));
    assert.equal(parts.length, 3, parts.join());
    assert.ok(parts.every((p) => Math.abs(length(join(out, p)) - 4) < 0.1));

    await tool('Join videos');
    await choose(file('trip.mkv'), file('more.mp4'));
    await press('Join');
    const joined = await saveAs('joined.mp4');
    assert.ok(Math.abs(length(joined) - 16) < 0.1);
    assert.equal(facts(joined).chapters.length, 2);

    await tool('Add sound to a video');
    await choose(file('trip.mkv'));
    await pick('Sound', file('song.wav'));
    await shot('clips-sound');
    await press('Add sound');
    await saveAs('sound.mp4');

    await tool('Subtitles');
    await choose(file('more.mp4'));
    await pick('Subtitle file', file('words.srt'));
    await press('Try 5 seconds');
    await view()
      .getByText(/About \d/)
      .waitFor({ timeout: 60000 });
    await shot('clips-subtitles');
    await press('Apply');
    assert.equal(kinds(await saveAs('words.mp4'), 'subtitle').length, 0);

    await tool('Watermark video');
    await choose(file('more.mp4'));
    await view().getByRole('textbox', { name: 'Text', exact: true }).fill('Draft');
    await shot('clips-watermark');
    await press('Add watermark');
    await saveAs('marked.mp4');

    await tool('Pictures from a video');
    await choose(file('trip.mkv'));
    await view().getByRole('radio', { name: 'Contact sheet' }).click();
    await press('Take pictures');
    await saveAs('sheet.jpg');
    await shot('clips-sheet');

    await tool('Convert and extract audio');
    await choose(file('song.wav'));
    await view().getByRole('combobox', { name: 'Save as' }).selectOption('aiff');
    await shot('clips-audio');
    await press('Process audio');
    assert.equal(kinds(await saveAs('song.aiff'), 'audio')[0].codec_name, 'pcm_s16be');
  },
  async access({ page, shot, tool, view }) {
    await page.setViewportSize({ width: 900, height: 600 });
    for (const name of ['Home', 'All tools', 'Batch', 'Settings']) {
      await page.getByRole('button', { name, exact: true }).first().click();
      await page.waitForTimeout(250);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${name} is ${wide}px too wide`);
      const nameless = await page.evaluate(() =>
        [...document.querySelectorAll('button, input, select, textarea, [role=tab]')]
          .filter(
            (e) =>
              e.checkVisibility() &&
              !(
                e.textContent.trim() ||
                e.getAttribute('aria-label') ||
                e.title ||
                e.labels?.length ||
                e.getAttribute('aria-labelledby')
              ),
          )
          .map((e) => e.outerHTML.slice(0, 120)),
      );
      assert.deepEqual(nameless, [], `${name} has controls without a name`);
      await shot(`small-${name.replace(' ', '-').toLowerCase()}`);
    }
    // 200% zoom of this window: settings move below the work, and everything can be scrolled to.
    await page.setViewportSize({ width: 512, height: 320 });
    for (const name of ['Batch', 'Prepare for upload', 'Compress PDF', 'Compress image', 'Check document']) {
      if (name === 'Batch') await page.getByRole('button', { name, exact: true }).click();
      else await tool(name);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${name} is ${wide}px too wide at 200%`);
      const add = view().getByRole('button', { name: /^Choose (files|a file)$/ });
      await add.scrollIntoViewIfNeeded();
      const [b, box] = [await add.boundingBox(), await view().locator('.files.empty').boundingBox()];
      assert.ok(b.y >= box.y && b.y + b.height <= box.y + box.height, `${name} cuts its file area off`);
      assert.ok(b.x >= 0 && b.x + b.width <= 512 && b.y >= 0 && b.y + b.height <= 320, `${name} can’t be scrolled to`);
      await shot(`zoom-${name.split(' ').join('-').toLowerCase()}`);
    }
    await page.setViewportSize({ width: 900, height: 600 });
    await page.getByRole('button', { name: 'Home', exact: true }).click();
    const reached = new Set();
    for (let i = 0; i < 40; i++) {
      await page.keyboard.press('Tab');
      reached.add(
        await page.evaluate(
          () =>
            document.activeElement?.getAttribute('aria-label')?.trim() || document.activeElement?.textContent?.trim(),
        ),
      );
      if (i === 8) await shot('focus');
    }
    assert.ok(
      [...reached].some((t) => t?.includes('Search tools')),
      'The search box can’t be reached with Tab',
    );
  },
  /** Every bar of tools: icons alone in a small window, each name beside its icon in a large one, and never cut off. */
  async 'tool-bars'({ page, answer, shot, tool, view, studio, choose, press }) {
    const sizes = [[900, 600], [1024, 640], [1280, 800], [1512, 900], [1720, 1000]];
    const check = async (what, bars, row = true) => {
      const named = [];
      for (const [width, height] of sizes) {
        await page.setViewportSize({ width, height });
        await page.waitForTimeout(150);
        const found = await view().evaluate((host) => {
          const shown = (e) => e.getClientRects().length > 0;
          return [...host.querySelectorAll('[class*="fit-"]')].filter((bar) => shown(bar) && bar.querySelector('.bar-word')).map((bar) => {
            const edge = bar.getBoundingClientRect();
            return {
              rows: new Set([...bar.querySelectorAll('button')].filter(shown).filter((e) => !e.closest('.menu')).map((e) => Math.round((e.getBoundingClientRect().top + e.getBoundingClientRect().bottom) / 12))).size,
              cut: [...bar.querySelectorAll('button')].filter(shown).filter((e) => e.getBoundingClientRect().right > edge.right + 1).length,
              tools: [...bar.querySelectorAll('button:has(.bar-word)')].filter(shown).map((e) => ({
                name: e.getAttribute('aria-label') ?? '',
                hint: e.title,
                icon: [...e.querySelectorAll('svg')].some(shown),
                word: [...e.querySelectorAll('span.bar-word')].some(shown),
                weight: getComputedStyle(e).fontWeight,
              })),
            };
          });
        });
        assert.equal(found.length, bars, `${what} at ${width}px`);
        for (const { cut, rows, tools } of found) {
          assert.equal(cut, 0, `${what}: tools are cut off at ${width}px`);
          if (row) assert.equal(rows, 1, `${what}: the tools take a second row at ${width}px`);
          for (const t of tools) {
            assert.ok(t.name && t.hint, `${what}: a tool has no name or hint: ${JSON.stringify(t)}`);
            // The menu for more tools is the only one whose icon stands in for its name.
            assert.ok(t.icon, `${what}: ${t.name} has no icon at ${width}px`);
            assert.equal(t.weight, '400', `${what}: ${t.name} is bold`);
            assert.equal(t.word, tools[0].word, `${what}: only some names are shown at ${width}px`);
          }
        }
        named.push(found.map((f) => f.tools[0].word));
        await shot(`bar-${what}-${width}`);
      }
      assert.ok(named.at(-1).every(Boolean), `${what}: names are missing in a large window`);
      return named;
    };
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.getByRole('toolbar', { name: 'PDF tools' }).getByRole('tab', { name: 'Edit', exact: true }).click();
    const pdf = await check('pdf', 1);
    assert.deepEqual(pdf.flat(), [false, false, false, true, true]);
    await answer('hills.jpg');
    await page.keyboard.press('ControlOrMeta+o');
    await page.getByRole('toolbar', { name: 'Image tools' }).waitFor();
    assert.equal((await check('image', 1))[0][0], false);
    await tool('Compare documents');
    await choose('survey.pdf', 'survey-revised.pdf');
    await press('Compare');
    await view().getByRole('radio', { name: 'Side by side' }).waitFor();
    await check('compare', 1);
    await tool('Data Studio');
    await check('data', 1);
    await tool('Developer Tools');
    await check('json-studio', 1);
    await view().getByTestId('tool-tab-utilities').click();
    await check('developer', 1);
    await view().getByRole('tab', { name: /Email Sandbox/ }).click();
    await view().getByRole('searchbox', { name: 'Search emails' }).waitFor();
    // This screen shows icons alone at every size, so each needs a name and a hint.
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height });
      await page.waitForTimeout(150);
      for (const bar of ['.mail-nav', '.mail-tools']) {
        const { edge, tools } = await view().locator(bar).evaluate((host) => ({
          edge: host.getBoundingClientRect().right,
          tools: [...host.querySelectorAll('button')].map((e) => {
            const at = e.getBoundingClientRect();
            return { name: e.getAttribute('aria-label') ?? '', hint: e.title, icon: !!e.querySelector('svg'), right: at.right, middle: Math.round((at.top + at.bottom) / 12) };
          }),
        }));
        assert.ok(tools.length >= 4, `email: ${bar} is missing tools at ${width}px`);
        assert.equal(new Set(tools.map((t) => t.middle)).size, 1, `email: ${bar} takes a second row at ${width}px`);
        for (const t of tools) {
          assert.ok(t.name && t.hint && t.icon, `email: a tool has no name, hint or icon: ${JSON.stringify(t)}`);
          assert.ok(t.right <= edge + 1, `email: ${t.name} is cut off at ${width}px`);
        }
      }
      await shot(`bar-email-${width}`);
    }
    await tool('Files');
    await check('files', 1);
    await tool('Capture and record', 'Capture & Record');
    await check('capture', 1);
    await studio();
    await press('New document');
    await page.getByRole('toolbar', { name: 'Markdown tools' }).waitFor();
    await check('markdown', 1);
  },

  async 'small-window'({ page, answer, shot, tool, view }) {
    for (const [width, height] of [[1440, 900], [900, 600]]) {
      await page.setViewportSize({ width, height });
      await page.getByRole('button', { name: 'All tools' }).first().click();
      await page.locator('.tool-item').first().waitFor();
      const uneven = await page.locator('.tool-item').evaluateAll((items) =>
        items
          .filter((item) => {
            const card = item.getBoundingClientRect();
            const words = item.querySelector('.grow').getBoundingClientRect();
            const name = item.querySelector('strong').getBoundingClientRect();
            const covered = [...item.querySelectorAll('.pin, .star')].some((b) => {
              const r = b.getBoundingClientRect();
              return r.bottom > name.top + 1.5 && r.left < name.right;
            });
            return covered || Math.abs(words.top - card.top - (card.bottom - words.bottom)) > 1;
          })
          .map((item) => item.innerText),
      );
      assert.deepEqual(uneven, [], `cards with uneven space or a covered name at ${width}px`);
    }
    // Reading that takes a moment is shown, by name.
    let release;
    const held = new Promise((done) => (release = done));
    await page.route('**/call', async (route) => {
      if (route.request().postDataJSON().do === 'open') await held;
      await route.continue();
    });
    await answer('survey.pdf');
    await page.keyboard.press('ControlOrMeta+o');
    await page.getByText('Opening survey.pdf…').waitFor();
    await shot('opening');
    release();
    await page.getByRole('toolbar', { name: 'PDF tools' }).waitFor();
    await page.getByText('Opening survey.pdf…').waitFor({ state: 'detached' });
    await page.unroute('**/call');
    const modes = page.getByRole('tablist', { name: 'Mode' });
    await modes.getByRole('tab', { name: 'Edit', exact: true }).click();
    const bar = await page.getByRole('toolbar', { name: 'PDF tools' }).boundingBox();
    assert.ok(bar.height <= 50, `the PDF tools take ${bar.height}px, a second row`);
    await shot('small-edit');
    await modes.getByRole('tab', { name: 'Pages', exact: true }).click();
    const cut = await view()
      .locator('.inspector')
      .evaluate((e) => e.scrollWidth - e.clientWidth);
    assert.ok(cut <= 0, `the page tools are cut off by ${cut}px`);
    await shot('small-pages');
    await page.getByRole('button', { name: 'Close survey.pdf' }).click();
    await tool('Find and redact');
    const [box, add] = [
      await view().locator('.files.empty').boundingBox(),
      await view().getByRole('button', { name: 'Choose a file' }).boundingBox(),
    ];
    assert.ok(add.y + add.height <= box.y + box.height, 'the button hangs out of the file area');
    // The tab that was just opened is on screen, and the keyboard goes on in it.
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    for (const name of ['Compress PDF', 'Check document', 'Compress image', 'Scan from a device', 'Copy files safely', 'Build a form', 'Compare documents', 'Prepare for upload', 'Clean before sharing']) await tool(name);
    await page.waitForTimeout(300);
    const [row, last] = [
      await page.getByRole('navigation', { name: 'Open work' }).boundingBox(),
      await page.getByRole('navigation', { name: 'Open work' }).getByRole('button', { name: 'Switch to Clean before sharing' }).boundingBox(),
    ];
    assert.ok(last.x >= row.x && last.x + last.width <= row.x + row.width + 1, 'the open tab is out of sight');
    assert.equal(await page.evaluate(() => document.activeElement?.id), 'main');
  },

  async 'email-sandbox'({ page, shot, tool, view, log }) {
    const basePort = 30000 + (Number(process.env.FF_PORT) || 4820) % 10000;
    const smtpPort = basePort + 100;
    const apiPort = basePort + 101;
    await page.setViewportSize({ width: 1280, height: 800 });
    await tool('Developer Tools');
    await view().getByRole('tab', { name: /Email Sandbox/ }).click();
    // The state is read from the service first.
    await view().getByTestId('mail-status').filter({ hasText: 'Stopped' }).waitFor();
    assert.match(await view().getByTestId('mail-smtp-status').innerText(), /SMTP: Stopped/);
    assert.match(await view().getByTestId('mail-api-status').innerText(), /API: Stopped/);

    // Configure isolated loopback ports and verify draft protection.
    await view().getByTestId('mail-tab-setup').click();
    const portInput = view().getByLabel('SMTP port');
    await portInput.fill(String(smtpPort));
    await view().getByTestId('mail-unsaved-badge').waitFor();
    const draftExample = await view().getByTestId('mail-example-code').innerText();
    assert.ok(!draftExample.includes(String(smtpPort)), 'unsaved draft must not leak into setup examples');
    assert.ok(!draftExample.includes('/api/messages/clear') && !draftExample.includes('clear --yes'));
    const apiInput = view().getByLabel('Local API port');
    await view().locator('.advanced-settings summary').first().click();
    await apiInput.fill(String(apiPort));
    await view().getByTestId('mail-save-project').click();
    await view().getByTestId('mail-unsaved-badge').waitFor({ state: 'detached' });
    await shot('email-sandbox-setup');

    // Start capture and send two synthetic sample emails.
    await view().getByTestId('mail-start-stop').click();
    await page.waitForFunction(
      () => document.querySelector('[data-testid="mail-smtp-status"]')?.textContent?.includes('Running'),
    );
    await view().getByTestId('mail-send-sample').click();
    await view().getByText(/Sample captured/).waitFor();
    await view().getByTestId('mail-send-sample').click();
    await view().getByRole('button', { name: /Inbox/ }).click();
    await page.waitForFunction(() => document.querySelectorAll('.mail-row').length >= 2);

    // Multi-select and compare two messages.
    await view().getByTestId('mail-select').click();
    const boxes = view().locator('.mail-row input[type="checkbox"]');
    await boxes.nth(0).check();
    await boxes.nth(1).check();
    await view().getByRole('button', { name: 'Compare two messages' }).click();
    await view().getByRole('region', { name: 'Message comparison' }).waitFor();
    await view().getByRole('button', { name: 'Close' }).click();

    // Open a message and inspect every tab.
    await view().locator('.mail-row-main').first().click();
    const frame = view().getByTestId('mail-preview-frame');
    await frame.waitFor();
    // The page reads where the links are. The email itself can still run nothing.
    assert.equal(await frame.getAttribute('sandbox'), 'allow-same-origin');
    await view().getByTestId('mail-show-images').check();
    await view().getByTestId('mail-compare-widths').check();
    await shot('email-sandbox-wide');
    const panel = view().locator('#devtool-panel');
    const previous = await panel.boundingBox();
    await view().getByRole('button', { name: 'Expand workspace' }).click();
    assert.ok((await panel.boundingBox()).width > previous.width);
    assert.ok(await view().getByTestId('mail-compare-widths').isChecked());
    assert.equal(await frame.count(), 2);
    assert.ok(await frame.first().isVisible() && await frame.last().isVisible());
    await shot('email-sandbox-expanded');
    await view().getByRole('button', { name: 'Restore workspace' }).click();
    assert.equal((await panel.boundingBox()).width, previous.width);
    assert.ok(await view().getByTestId('mail-compare-widths').isChecked());
    assert.equal(await frame.count(), 2);
    assert.ok(await frame.first().isVisible() && await frame.last().isVisible());
    for (const tab of ['text', 'html', 'headers', 'raw', 'checks', 'spam', 'tools', 'preview']) {
      await view().getByTestId(`mail-detail-tab-${tab}`).click();
    }

    await view().getByTestId('mail-compare-widths').uncheck();

    // Links open only when they are chosen, attached files fit the viewer, and spam is scored here.
    const made = readFileSync(join(root, 'crates/pdf/tests/made/writer.pdf')).toString('base64');
    const lines = [
      'EHLO shop.test',
      'MAIL FROM:<orders@example.com>',
      'RCPT TO:<sam@example.org>',
      'DATA',
      [
        'From: Harbour Shop <orders@example.com>',
        'To: sam@example.org',
        'Subject: Confirm your address',
        'MIME-Version: 1.0',
        'Content-Type: multipart/mixed; boundary=part',
        '',
        '--part',
        'Content-Type: text/html; charset=utf-8',
        '',
        '<html><body><p><a href="http://localhost:3000/verify?a=1&amp;b=2">Confirm</a></p>',
        '<p><a href="https://example.net/login">https://example.org/login</a> <a href="file:///etc/hosts">File</a></p>',
        '<script>parent.hacked = true</script></body></html>',
        '--part',
        'Content-Type: application/pdf; name="writer.pdf"',
        'Content-Disposition: attachment; filename="writer.pdf"',
        'Content-Transfer-Encoding: base64',
        '',
        made.replace(/.{76}/g, '$&\r\n'),
        '--part--',
        '.',
      ].join('\r\n'),
      'QUIT',
    ];
    await new Promise((done, fail) => {
      const socket = connect(smtpPort, '127.0.0.1');
      socket.on('data', (d) => /^\d{3} /m.test(d.toString()) && lines.length && socket.write(`${lines.shift()}\r\n`));
      socket.on('close', done);
      socket.on('error', fail);
    });
    await view().locator('.mail-row-main', { hasText: 'Confirm your address' }).first().click();
    const opened = async () => (await log()).filter((l) => l.startsWith('link ') || l.startsWith('lookup ') || l.startsWith('visit '));
    // Links stay strictly copy-only and never open a browser or trigger DNS/network calls.
    await view().getByRole('button', { name: 'Copy link: Confirm', exact: true }).click();
    await page.getByText(/Copied/i).first().waitFor();
    await view().getByRole('button', { name: 'Copy link: https://example.org/login' }).click();
    await page.getByText('This link goes somewhere else').waitFor();
    await page.getByRole('button', { name: 'Copy target' }).click();
    assert.deepEqual(await opened(), [], 'email links and checks must never open externally or look up domains');
    assert.equal(await view().getByTestId('mail-link').count(), 2, 'a file address is no link');
    assert.equal(await page.evaluate(() => window.hacked), undefined, 'the email ran something');
    await shot('email-sandbox-links');
    const cutOff = await view()
      .locator('.detail-tabs')
      .evaluate((e) => [...e.children].filter((t) => t.getBoundingClientRect().right > e.getBoundingClientRect().right + 1).length);
    assert.equal(cutOff, 0, 'every tab of an email is in view');

    await view().getByTestId('mail-files').getByRole('button', { name: /Preview/ }).click();
    const stage = page.getByTestId('mail-attachment-stage');
    await stage.locator('img').waitFor();
    for (const [width, height] of [
      [1024, 640],
      [1280, 800],
    ]) {
      await page.setViewportSize({ width, height });
      await until(
        () => stage.evaluate((e) => e.scrollWidth <= e.clientWidth && e.scrollHeight <= e.clientHeight && e.clientWidth > innerWidth * 0.8),
        `the page fits at ${width}`,
      );
    }
    await shot('email-sandbox-file');
    await page.keyboard.press('Escape');

    // HTML checks (MailSupport) renders offline compatibility estimates and jumps to source lines.
    await view().getByTestId('mail-detail-tab-checks').click();
    await view().getByText('Mail app support').waitFor();
    const supportLine = view().locator('[data-testid="mail-support-issue"] button.link').first();
    if (await supportLine.count()) {
      await supportLine.click();
      await view().getByTestId('mail-source').waitFor();
    }

    await view().getByTestId('mail-detail-tab-spam').click();
    await view().getByTestId('mail-spam-score').waitFor();
    await view().getByTestId('mail-spam-rules').getByText('MISSING_DATE').waitFor();
    await view().getByText('Add a correct Date header.').waitFor();
    assert.equal(await view().getByTestId('mail-check-blacklists').count(), 0, 'online blacklist button must not exist');
    assert.equal(await view().getByTestId('mail-blacklists').count(), 0, 'online blacklist section must not exist');
    assert.deepEqual(await opened(), [], 'spam checks must remain 100% offline');
    await shot('email-sandbox-spam');

    // Narrow layout shows Back button and avoids horizontal overflow.
    await page.setViewportSize({ width: 640, height: 700 });
    await view().getByRole('button', { name: 'Back to inbox' }).click();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 2);
    assert.equal(overflow, false, 'narrow viewport must not overflow horizontally');
    await shot('email-sandbox-narrow');
    await page.setViewportSize({ width: 1280, height: 800 });

    // Simulation warning banner and recovery.
    await view().getByTestId('mail-tab-simulate').click();
    await view().getByRole('button', { name: 'Preset: 451 retry once' }).click();
    await view().getByRole('button', { name: 'Save rules' }).click();
    await view().getByTestId('mail-sim-warning').waitFor();
    await shot('email-sandbox-simulate');
    await view().getByTestId('mail-disable-simulations').click();
    await view().getByTestId('mail-sim-warning').waitFor({ state: 'detached' });

    // Activity & storage view.
    await view().getByTestId('mail-tab-activity').click();
    await view().getByText('Recent activity (redacted)').waitFor();

    // Stop sandbox cleanly.
    await view().getByTestId('mail-start-stop').click();
    await page.waitForFunction(
      () => document.querySelector('[data-testid="mail-smtp-status"]')?.textContent?.includes('Stopped'),
    );
  },
};

// SANE brings a simulated scanner; its settings are kept apart from those of this computer.
const systemDirs = ['/usr/bin', '/opt/homebrew/bin', '/usr/local/bin'];
const simulated = systemDirs.some((d) => existsSync(join(d, 'scanimage')));
const skip = (reason) => ({ skipped: reason });
if (simulated) {
  const d = mkdtempSync(join(tmpdir(), 'ff-sane-'));
  writeFileSync(join(d, 'dll.conf'), 'test\n');
  writeFileSync(
    join(d, 'test.conf'),
    'number_of_devices 1\nmode Color\ndepth 8\nresolution 75\ntest-picture "Solid white"\nsource "Flatbed"\n',
  );
  process.env.SANE_CONFIG_DIR = d;
  process.on('exit', () => rmSync(d, { recursive: true, force: true }));
}

// Programs in place of the printing system. They answer as it does and keep what they were given.
{
  const d = mkdtempSync(join(tmpdir(), 'ff-print-')),
    say = (name, body) => writeFileSync(join(d, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  say(
    'lpstat',
    `case "$1" in -d) echo 'system default destination: Test_Printer';; -e) echo Test_Printer;;
-l) printf 'printer Test_Printer is idle.  enabled since today\\n\\tAlerts: media-low-warning\\n';;
-a) echo 'Test_Printer accepting requests since today';; esac`,
  );
  say(
    'lpoptions',
    `echo 'PageSize/Media Size: *A4 A4.Borderless Letter'
echo 'InputSlot/Media Source: *Auto Tray2'
echo 'Duplex/2-Sided Printing: *None DuplexNoTumble DuplexTumble'
echo 'ColorModel/Output Mode: Gray *RGB'`,
  );
  say('lp', `printf '%s\\n' "$@" > '${d}/sent.txt'\nfor f in "$@"; do :; done\ncp "$f" '${d}/sent.pdf'`);
  mkdirSync(join(d, 'ppd'));
  writeFileSync(
    join(d, 'ppd/Test_Printer.ppd'),
    '*ImageableArea A4/A4: "12 14 580 830"\n*InputSlot Tray2/Large tray: ""\n*PaperDimension A4/A4: "595 842"\n',
  );
  process.env.FF_PRINTING = d;
  process.on('exit', () => rmSync(d, { recursive: true, force: true }));
}

if (shots) mkdirSync(shots, { recursive: true });
let failed = 0;
const one = async ([name, flow], port) => {
  const started = Date.now();
  const app = await launch({ port, theme: process.env.FF_THEME ?? 'light' });
  app.page.setDefaultTimeout(10000);
  try {
    const result = await flow(helpers(app));
    assert.deepEqual(app.errors, [], 'the page reported errors');
    assert.deepEqual(app.remote, [], 'the page contacted another computer');
    if (result?.skipped && process.env.FF_REQUIRE_FLOWS) throw new Error(result.skipped);
    if (result?.skipped) return console.log(`SKIP ${name}: ${result.skipped}`);
    console.log(`ok   ${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
  } catch (e) {
    failed++;
    console.log(
      `FAIL ${name}: ${e.message}`,
      app.errors,
      'unanswered:',
      app.waiting(),
      'refused:',
      app.refused,
      'said:',
      app.notices.slice(-6),
    );
    if (shots) await app.page.screenshot({ path: join(shots, `failed-${name}.png`) });
  } finally {
    await app.close();
  }
};
/** Runs a flow in a program of its own. A check that stops one flow must not make the other miss a message. */
const apart = (name, port) =>
  new Promise((done) => {
    const env = { ...process.env, FF_ALONE: '1', FF_PORT: String(port) };
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), name], { env, stdio: 'inherit' });
    child.on('error', (e) => done(console.log(`FAIL ${name}: ${e.message}`) ?? 1));
    child.on('exit', (code) => done(code === 0 ? 0 : 1));
  });
// A name used twice would drop the first flow without a word.
const written = readFileSync(fileURLToPath(import.meta.url), 'utf8').match(/^  async '?[\w-]+'?\(/gm);
assert.equal(written.length, Object.keys(flows).length, 'two flows have the same name');
// Every flow there is. One that is lost or renamed, or added without being named here, fails the run.
const expected = `
  images picture-studio upload wall history document unfinished capture edit onward recovery rebuild columns
  objects trust signing convert scan forms build share batch transfer jobs credit prepare ask foresee collide squeeze
  languages models review reviewing comparing printing assembling tables webpage markdown write outside grids
  studio drawings papers device profiles jam clips access tool-bars small-window json-studio developer-tools text-base64 developer-files data-studio updates reviewed-ledger email-sandbox
`
  .trim()
  .split(/\s+/);
assert.deepEqual(
  {
    missing: expected.filter((n) => !(n in flows)),
    unlisted: Object.keys(flows).filter((n) => !expected.includes(n)),
  },
  { missing: [], unlisted: [] },
  'the flows are not the ones listed above',
);
const wanted = process.argv.slice(2);
assert.equal(new Set(wanted).size, wanted.length, 'a flow was requested twice');
const unknown = wanted.filter((n) => !Object.hasOwn(flows, n));
assert.deepEqual(unknown, [], 'there are no such flows');
const list = Object.keys(flows).filter((n) => !wanted.length || wanted.includes(n));
const first = Number(process.env.FF_PORT) || 4820;
if (process.env.FF_ALONE) {
  assert.equal(list.length, 1, 'an isolated run needs exactly one flow');
  await one([list[0], flows[list[0]]], first);
} else {
  // Two at a time keeps timing realistic on small machines.
  let next = 0;
  await Promise.all(
    [0, 1].map(async () => {
      while (next < list.length) {
        const i = next++;
        // Added after the wait: another loop counts into the same total meanwhile.
        const code = await apart(list[i], first + i);
        failed += code;
      }
    }),
  );
}
process.exitCode = failed ? 1 : 0;
