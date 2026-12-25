import { describe, expect, it } from 'vitest';
import {
  buildQueryString,
  computeTextStats,
  inspectUnicodeText,
  parseQueryString,
  parseSafePreset,
  runHtmlEntities,
  runPipeline,
  runUrlTransform,
  serializeSafePreset,
  transformCaseText,
  transformEscape,
  transformLines,
} from '@/lib/devtools/textTransforms';
import {
  builderStateToCron,
  computeCronNextRuns,
  convertTimestamp,
  convertTimestampBatch,
  cronToBuilderState,
  formatUuidList,
  generateUuidBatch,
  validateUuidBits,
} from '@/lib/devtools/utilities';
import {
  buildHarRows,
  compareEnvDetailed,
  compareHarEntries,
  compareMultiEnv,
  exportKeysOnlyTemplate,
  exportMaskedEnvReport,
  filterAndSortHarRows,
  filterLogEntries,
  foldRepeatedEvents,
  inspectJwtDetailed,
  maskedEventJson,
  parseLogEntries,
  summarizeHar,
} from '@/lib/devtools/diagnostics';
import {
  buildMultiStopGradient,
  buildPaletteSwatches,
  evaluateContrastAlpha,
  parseAnyColor,
  rgbaToHsl,
  rgbaToOklch,
  sanitizeCssForPreview,
} from '@/lib/devtools/design';
import {
  buildCalendarQrPayload,
  buildEmailQrPayload,
  buildPhoneQrPayload,
  buildSmsQrPayload,
  calculateMissingEan13Digit,
  calculateSheetCapacity,
  computePrintDimensions,
  parseBatchInput,
} from '@/lib/devtools/codes';
import { acceptPendingTransfer, pendingTransfer, prepareTransfer } from '@/lib/devtools/transfers';

describe('Phase 2: text transforms & safe pipelines', () => {
  it('encodes and decodes URL values and preserves repeated keys and empty values in query round-trips', () => {
    const enc = runUrlTransform('tea & cake', 'encode', false);
    expect(enc.output).toBe('tea%20%26%20cake');
    expect(runUrlTransform(enc.output, 'decode', false).output).toBe('tea & cake');
    expect(runUrlTransform('bad%ZZ', 'decode', false).ok).toBe(false);

    const parsed = parseQueryString('tag=a&tag=b&empty=#sec', false);
    expect(parsed.pairs).toHaveLength(3);
    expect(parsed.fragment).toBe('sec');
    expect(buildQueryString(parsed, false)).toBe('tag=a&tag=b&empty=#sec');
  });

  it('escapes and unescapes HTML entities while reporting unknown entities literally', () => {
    expect(runHtmlEntities('<b>&</b>', 'escape').output).toBe('&lt;b&gt;&amp;&lt;/b&gt;');
    const dec = runHtmlEntities('&lt;p&gt;&copy;&unknownentity;&lt;/p&gt;', 'unescape');
    expect(dec.output).toBe('<p>©&unknownentity;</p>');
    expect(dec.warnings.join(' ')).toMatch(/unknown/i);
  });

  it('inspects Unicode special marks and normalizes with NFC/NFD', () => {
    const insp = inspectUnicodeText('e\u0301\u200B', 'none');
    expect(insp.output).toContain('combining-mark');
    expect(insp.output).toContain('zero-width');
    const nfc = inspectUnicodeText('e\u0301', 'NFC');
    expect(nfc.output).toBe('é');
  });

  it('processes lines, case conversions, escapes and text stats', () => {
    const lines = transformLines(' pear \napple\npear\n\n', {
      trim: true,
      removeEmpty: true,
      dedup: 'keep-first',
      sort: 'lex-asc',
      caseSensitive: true,
      lineEnding: 'lf',
      finalNewline: 'strip',
    });
    expect(lines.output).toBe('apple\npear');
    expect(transformCaseText('orderID_42', 'kebab').output).toBe('order-id-42');
    expect(transformCaseText('hello world', 'camel').output).toBe('helloWorld');
    expect(transformEscape('a\nb', 'json', 'escape').output).toBe('"a\\nb"');
    expect(transformEscape('"a\\nb"', 'json', 'unescape').output).toBe('a\nb');
    expect(transformEscape('\\q', 'json', 'unescape').ok).toBe(false);

    const stats = computeTextStats('alpha beta\nalpha beta\ngamma');
    expect(stats.lines).toBe(3);
    expect(stats.uniqueLines).toBe(2);
    expect(stats.words).toBe(5);
  });

  it('runs step pipelines, stops on first failure and exports presets without input or secrets', () => {
    const pipe = runPipeline('tea & cake', [
      { id: '1', kind: 'url-encode', enabled: true, label: 'URL encode' },
      { id: '2', kind: 'base64-encode', enabled: true, label: 'Base64 encode' },
    ]);
    expect(pipe.ok).toBe(true);
    expect(pipe.output).toBe(btoa('tea%20%26%20cake'));

    const fail = runPipeline('not@valid', [
      { id: '1', kind: 'base64-decode', enabled: true, label: 'Base64 decode' },
      { id: '2', kind: 'url-encode', enabled: true, label: 'URL encode' },
    ]);
    expect(fail.ok).toBe(false);
    expect(fail.failedStepIndex).toBe(0);

    const preset = serializeSafePreset('Demo', [
      { id: '1', kind: 'base64-encode', enabled: true, label: 'Base64 encode', options: { urlSafe: true } },
    ]);
    expect(preset).not.toContain('SECRET_VALUE');
    const reparsed = parseSafePreset(preset);
    expect(reparsed.ok).toBe(true);
  });
});

describe('Phase 2: Dev Utilities (UUID, Timestamp, Cron)', () => {
  it('generates valid v4 and v7 UUID batches and reformats without changing IDs', () => {
    for (const version of ['v4', 'v7'] as const) {
      const batch = generateUuidBatch(version, 5, 1735689600000);
      expect(batch.ok).toBe(true);
      if (!batch.ok) continue;
      for (const id of batch.ids) {
        const check = validateUuidBits(id);
        expect(check.valid).toBe(true);
        expect(check.version).toBe(version === 'v4' ? 4 : 7);
      }
      const noHyphen = formatUuidList(batch.ids, { uppercase: true, hyphens: false, format: 'text' }).split('\n');
      expect(noHyphen[0]).toBe(batch.ids[0]!.replace(/-/g, '').toUpperCase());
    }
    expect(generateUuidBatch('v4', 0).ok).toBe(false);
  });

  it('converts timestamps, detects DST ambiguity/gaps and reports batch row errors', () => {
    const s = convertTimestamp('1735689600', 'seconds', 'UTC');
    const ms = convertTimestamp('1735689600000', 'milliseconds', 'UTC');
    expect(s.ok && ms.ok && s.utcIso === '2025-01-01T00:00:00.000Z' && ms.utcIso === s.utcIso).toBe(true);

    const ambiguous = convertTimestamp('2025-11-02 01:30', 'local', 'America/New_York');
    expect(ambiguous.ok && ambiguous.candidates?.length === 2).toBe(true);

    const gap = convertTimestamp('2025-03-09 02:30', 'local', 'America/New_York');
    expect(gap.ok).toBe(false);

    const batch = convertTimestampBatch('1735689600\nnot-a-time', 'auto', 'UTC');
    expect(batch.rows).toHaveLength(2);
    expect(batch.rows[0]!.ok).toBe(true);
    expect(batch.rows[1]!.ok).toBe(false);
  });

  it('validates cron, round-trips simple builder and computes timezone-aware occurrences', () => {
    const b = cronToBuilderState('0 9 * * 1-5');
    expect(b && builderStateToCron(b)).toBe('0 9 * * 1-5');
    expect(cronToBuilderState('0,30 9 * * 1-5')).toBeNull();

    const next = computeCronNextRuns('0 9 * * 1-5', Date.parse('2025-01-03T12:00:00Z'), 'America/New_York', 3);
    expect(next.ok).toBe(true);
    if (next.ok) {
      expect(next.runs).toHaveLength(3);
      expect(next.runs[0]!.offsetLabel).toBe('UTC-05:00');
    }
    expect(computeCronNextRuns('61 9 * * *').ok).toBe(false);
  });
});

describe('Phase 3: Diagnostics (Logs, .env, HAR, JWT)', () => {
  it('groups stack traces, folds repeats and keeps masked JSON free of secrets', () => {
    const raw =
      '2026-01-15T10:00:00Z ERROR Failed token=sk_test_super_secret\n' +
      '    at pay (orders.ts:12)\n' +
      '2026-01-15T10:00:05Z ERROR Failed token=sk_test_super_secret\n' +
      '2026-01-15T10:00:06Z INFO Done';
    const events = parseLogEntries(raw);
    expect(events).toHaveLength(3);
    expect(events[0]!.continuationLines).toHaveLength(1);
    const filtered = filterLogEntries(events, { severity: 'ERROR', query: '', caseSensitive: false, includeUntimed: true });
    expect(filtered.matched).toHaveLength(2);
    expect(foldRepeatedEvents(filtered.matched)).toHaveLength(1);
    expect(maskedEventJson(events[0]!)).not.toContain('sk_test_super_secret');
  });

  it('compares .env files accurately and masks secrets in ordinary reports', () => {
    const left = 'PORT=3000\nAPI_SECRET=OLD_SECRET_111\nEMPTY=\nDUP=1\nDUP=2\nbadline';
    const right = 'PORT=4000\nAPI_SECRET=NEW_SECRET_222\nADDED=yes';
    const res = compareEnvDetailed(left, right);
    expect(res.counts.changed).toBe(2); // PORT + API_SECRET
    expect(res.counts.added).toBe(1);
    expect(res.counts.removed).toBe(2); // EMPTY + DUP
    expect(res.baselineWarnings.some((w) => w.kind === 'duplicate')).toBe(true);
    expect(res.baselineWarnings.some((w) => w.kind === 'parse')).toBe(true);

    const report = exportMaskedEnvReport(res.rows);
    expect(report).not.toContain('OLD_SECRET_111');
    expect(report).not.toContain('NEW_SECRET_222');
    expect(exportKeysOnlyTemplate(res.rows)).toContain('PORT=');

    const multi = compareMultiEnv([
      { name: 'dev', text: 'A=1\nB=2' },
      { name: 'prod', text: 'A=1\nC=3' },
    ]);
    expect(multi.keys).toEqual(['A', 'B', 'C']);
  });

  it('summarizes, filters, sorts and compares HAR entries', () => {
    const rows = buildHarRows([
      {
        method: 'GET',
        url: 'https://api.example.test/a',
        status: 200,
        timeMs: 50,
        requestHeaders: [],
        responseHeaders: [{ name: 'Content-Length', value: '100', masked: false }],
        requestBody: null,
        responseBody: null,
        requestBodyMasked: false,
        responseBodyMasked: false,
      },
      {
        method: 'POST',
        url: 'https://api.example.test/b',
        status: 500,
        timeMs: 320,
        requestHeaders: [],
        responseHeaders: [],
        requestBody: null,
        responseBody: null,
        requestBodyMasked: false,
        responseBodyMasked: false,
      },
    ]);
    const stats = summarizeHar(rows);
    expect(stats.failed).toBe(1);
    expect(stats.slowestMs).toBe(320);
    const filtered = filterAndSortHarRows(rows, {
      query: '',
      method: 'ALL',
      statusFamily: 'failed',
      host: 'ALL',
      sortBy: 'duration',
      sortDir: 'desc',
    });
    expect(filtered).toHaveLength(1);
    const cmp = compareHarEntries(rows, [rows[0]!]);
    expect(cmp.some((c) => c.status === 'removed')).toBe(true);
  });

  it('decodes JWT timing states accurately against a fixed clock and stays unverified', () => {
    const makeJwt = (payload: object) =>
      `${btoa('{"alg":"HS256"}').replace(/=+$/, '')}.${btoa(JSON.stringify(payload)).replace(/=+$/, '')}.sig`;
    const ref = Date.parse('2026-01-01T00:00:00Z');
    const expired = inspectJwtDetailed(makeJwt({ exp: Math.floor(ref / 1000) - 10 }), ref);
    expect(expired.verified).toBe(false);
    expect(expired.timingStatus).toBe('Past stated expiry');

    const future = inspectJwtDetailed(makeJwt({ nbf: Math.floor(ref / 1000) + 60 }), ref);
    expect(future.timingStatus).toBe('Before stated start');

    const noExp = inspectJwtDetailed(makeJwt({ sub: 'u1' }), ref);
    expect(noExp.timingStatus).toBe('No expiry supplied');
    expect(inspectJwtDetailed('a.b').failedSegment).toBe('layout');
  });
});

describe('Phase 4: Design & Web Helpers', () => {
  it('converts colors, builds palettes, evaluates alpha WCAG contrast and sanitizes CSS', () => {
    const black = parseAnyColor('#000')!;
    expect(rgbaToHsl(black).l).toBe(0);
    expect(rgbaToOklch(parseAnyColor('#ffffff')!).l).toBeCloseTo(1, 2);
    expect(buildPaletteSwatches(parseAnyColor('#0d5c36')!).shades).toHaveLength(6);

    expect(evaluateContrastAlpha('#000', '#fff')?.displayRatio).toBe('21.00');
    expect(evaluateContrastAlpha('#333', '#333')?.displayRatio).toBe('1.00');
    const alphaLight = evaluateContrastAlpha('rgba(0,0,0,0.5)', 'transparent', '#ffffff')!;
    const alphaDark = evaluateContrastAlpha('rgba(0,0,0,0.5)', 'transparent', '#111111')!;
    expect(alphaLight.rawRatio).not.toBe(alphaDark.rawRatio);

    const grad = buildMultiStopGradient('linear', 90, [
      { id: 1, color: '#000000', position: 0, opacity: 1 },
      { id: 2, color: '#ff0000', position: 50, opacity: 1 },
      { id: 3, color: '#ffffff', position: 50, opacity: 1 },
    ]);
    expect(grad).toContain('50%, #ffffff 50%');

    const safe = sanitizeCssForPreview('@import url("https://bad.test/a.css"); .x { background: url(https://bad.test/b.png); }');
    expect(safe.blockedImports).toBe(1);
    expect(safe.blockedRemoteUrls).toBe(1);
  });
});

describe('Phase 5 & 6: QR & Barcodes + Connected transfers', () => {
  it('builds extended QR payloads, calculates EAN-13 digit, print sizing and batch sheet capacity', () => {
    expect(buildEmailQrPayload('hi@example.test', 'Hello', 'Body')).toContain('mailto:hi@example.test?');
    expect(buildPhoneQrPayload('+1 555 0100')).toBe('tel:+1 555 0100');
    expect(buildSmsQrPayload('5550100', 'Hi')).toBe('SMSTO:5550100:Hi');
    expect(buildCalendarQrPayload({ summary: 'Demo;1', start: '2026-06-01T09:00:00Z' })).toContain('SUMMARY:Demo\\;1');
    expect(calculateMissingEan13Digit('400638133393')).toBe('4006381333931');
    expect(computePrintDimensions(40, 300, 29).moduleScalePx).toBeGreaterThan(0);

    const csv = 'payload,label,copies\n4006381333931,Good,1\n4006381333932,Bad,1\n4006381333931,Dup,1';
    const parsed = parseBatchInput(csv, 'ean13');
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.summary.validCount).toBe(2);
      expect(parsed.summary.invalidCount).toBe(1);
      expect(parsed.summary.duplicateNames).toBe(0);
    }

    const sheet = calculateSheetCapacity({
      pageWidthMm: 210,
      pageHeightMm: 297,
      marginMm: 10,
      gapMm: 4,
      columns: 2,
      rows: 3,
      totalLabels: 8,
    });
    expect(sheet.fits).toBe(true);
    expect(sheet.pageCount).toBe(2);
  });

  it('restricts session-only transfers to the four redesigned workspaces', () => {
    expect(
      prepareTransfer({
        sourceTool: 'structured',
        sourceLabel: 'JSON',
        destinationTool: 'text',
        destinationMode: 'transform',
        kind: 'text',
        summary: 'blocked',
        content: 'hello',
      }).ok,
    ).toBe(false);

    const ok = prepareTransfer({
      sourceTool: 'http-jwt',
      sourceLabel: 'JWT',
      destinationTool: 'utilities',
      destinationMode: 'timestamp',
      kind: 'timestamp',
      summary: 'exp claim',
      content: '1735689600',
    });
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      pendingTransfer.value = ok.payload;
      expect(acceptPendingTransfer(ok.payload.id)?.content).toBe('1735689600');
      expect(pendingTransfer.value).toBeNull();
    }
  });
});

it('keeps commas in quoted code payloads and rejects impossible copy counts', () => {
  const result = parseBatchInput('payload,copies\n"a,b",1\n"c",101', 'qr');
  expect(result.ok).toBe(true);
  if (result.ok) {
    expect(result.summary.rows[0]?.payload).toBe('a,b');
    expect(result.summary.invalidCount).toBe(1);
    expect(result.summary.totalLabels).toBe(1);
  }
  expect(parseBatchInput('"unclosed,2', 'qr').ok).toBe(false);
});
it('previews replacement groups only on complete bounded searches', async () => {
  const { testRegexBounded } = await import('@/lib/regex');
  expect(testRegexBounded('order-(\\d+)', 'order-7', 'g', 200, 'id:$1').replacement).toBe('id:7');
  expect(testRegexBounded('a', 'aaa', 'g', 1, 'b').replacement).toBeUndefined();
});

it('orders newly added gradient stops without reversing hard edges', () => {
  const stops = [0, 100, 50].map((position, id) => ({ id, color: '#112233', opacity: 1, position }));
  expect(buildMultiStopGradient('linear', 135, stops)).toBe('linear-gradient(135deg, #112233 0%, #112233 50%, #112233 100%)');
  expect(stops.map((s) => s.position)).toEqual([0, 100, 50]);
});

it('refuses invalid sheet settings before a save and counts used slots only once', () => {
  const settings = {
    pageWidthMm: 210,
    pageHeightMm: 297,
    columns: 2,
    rows: 3,
    marginMm: 10,
    gapMm: 4,
    totalLabels: 8,
    startSlot: 6,
  };
  expect(calculateSheetCapacity(settings).pageCount).toBe(3);
  for (const invalid of [
    { columns: 0 },
    { rows: 1.5 },
    { marginMm: -1 },
    { gapMm: NaN },
    { pageWidthMm: 501 },
    { totalLabels: 5001 },
    { startSlot: 7 },
    { columns: 1, rows: 1, totalLabels: 251, startSlot: 1 },
  ]) {
    expect(calculateSheetCapacity({ ...settings, ...invalid }).fits).toBe(false);
  }
});
it('marks captions that cannot fit on a single line and long QR payloads for review', () => {
  const b = parseBatchInput(
    JSON.stringify([{ payload: 'ok', label: 'A\nB' }, { payload: '⭐'.repeat(1500) }, { payload: 'a', label: 'ok', copies: 2 }]),
    'qr',
  );
  expect(b.ok && b.summary.invalidCount).toBe(2);
  expect(b.ok && b.summary.totalLabels).toBe(2);
});

it('keeps printed source row numbers and refuses ambiguous columns or rounded numeric identifiers', () => {
  const list = parseBatchInput('\npayload,label\n\n"0012","Product"', 'code128');
  expect(list.ok && list.summary.rows[0]).toMatchObject({ row: 4, payload: '0012' });
  expect(parseBatchInput('label,copies\nItem,2', 'qr').ok).toBe(false);
  expect(parseBatchInput('payload,value\nABC,DEF', 'qr').ok).toBe(false);
  expect(parseBatchInput('[{"payload":9007199254740993}]', 'qr').ok).toBe(false);
});
