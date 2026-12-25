import { describe, expect, it } from 'vitest';
import table from '@/lib/mail-support.json';
import { MAIL_APPS, MAIL_FAMILIES, NOT_LOOKED_FOR, findFeatures, percent, supportReport } from '@/lib/mailSupport';

const every = ['desktop', 'mobile', 'web'] as const;
const report = (html: string, families = MAIL_FAMILIES) => supportReport(findFeatures(html), families, [...every]);

// Uses each feature of the table once.
const direct = Object.keys(table.features)
  .filter((s) => /^css-(?!at-|pseudo-|selector-|unit-|function-)/.test(s))
  .map((s) => `${s.slice(4)}: x;`)
  .join('\n');
const EVERYTHING = `<!DOCTYPE html>
<html lang="en" dir="ltr" amp4email><!-- note -->
<head><meta name="color-scheme" content="light"><base href="https://a.test/"><link rel="stylesheet" href="x.css"><title>x</title>
<style>/* note */
@import url("x.css"); @font-face { font-family: x }
@keyframes a { from { left: 0 } } @supports (display: grid) { p { color: red } }
@media (hover) and (orientation: landscape) and (prefers-color-scheme: dark) and (prefers-reduced-motion) and (-webkit-min-device-pixel-ratio: 2) { p { color: red } }
.a.b, #c > p + p ~ p b, [title], * { & i { color: red } }
${'active checked default first-child first-of-type focus-visible focus-within focus has(p) hover lang(en) last-child last-of-type link not(p) nth-child(2n+1) nth-last-child(1) nth-last-of-type(1) nth-of-type(1) only-child only-of-type target visited :after :before :first-letter :first-line :marker :placeholder'
  .split(' ')
  .map((p) => `p:${p} { color: red }`)
  .join('\n')}
p { ${direct} display: block; } p { display: flex; flex-direction: column; flex-wrap: wrap } p { display: grid; grid-template-rows: 1fr } p { display: none }
p { --x: 1; color: var(--x) !important; border: 1px; border-inline: 1ch; border-inline-start: 1cm; border-inline-start-color: red; border-start-start-radius: 1em; block-size: 1ex; margin-inline: 1in; margin-inline-start: 1mm; margin-block-start: 1pc;
 padding-inline: 1pt; padding-inline-start: 1rem; padding-block-start: 1vh; left: 1vmax; gap: 1vmin; columns: 2; scroll-snap-type: x; width: 1vw; height: 10%; max-width: calc(1px + 1px); min-width: clamp(1px, 2px, 3px); max-height: max(1px, 2px); min-height: min(1px, 2px);
 width: fit-content; color: light-dark(red, blue); color: oklch(1 1 1); color: rgb(1 1 1); color: rgba(1, 1, 1, 1); color: initial; font: 1px system-ui;
 background: linear-gradient(red, blue), radial-gradient(red, blue), conic-gradient(red, blue) }
</style></head>
<body background="x.bmp">
${'abbr acronym address audio bdi blockquote code del dfn dialog div form h1 hr marquee meter object p picture pre progress rp rt ruby select small span strike strong svg table textarea video wbr ul section'
  .split(' ')
  .map((e) => `<${e}></${e}>`)
  .join('')}
<table align="left" cellpadding="0" cellspacing="0" width="1" height="1"><td valign="top"></td></table>
<p role="note" aria-describedby="a" aria-hidden="true" aria-label="a" aria-labelledby="a" aria-live="polite" hidden inert popover></p>
<a href="#top" target="_blank">a</a><a href="mailto:a@b.test">b</a><button type="reset" command="close"></button><button></button>
${'checkbox hidden radio reset submit text'
  .split(' ')
  .map((t) => `<input type="${t}" required>`)
  .join('')}
${'avif gif heic ico jpg mp4 png svg tiff webp'
  .split(' ')
  .map((e) => `<img src="https://a.test/x.${e}">`)
  .join('')}
<img src="data:image/png;base64,AAAA" srcset="a.png 2x" loading="lazy" usemap="#m">
</body></html>`;

describe('what an email uses', () => {
  it('recognises every feature of the table, apart from the few it names', () => {
    const found = findFeatures(EVERYTHING);
    expect(Object.keys(table.features).filter((s) => !found.has(s))).toEqual(NOT_LOOKED_FOR);
  });

  it('gives the line of each use', () => {
    const found = findFeatures(
      '<p>a</p>\n<style>\n\n.a { color: red;\n  opacity: 0.5 }\n</style>\n<p style="margin: 0;\n opacity: 1">b</p>',
    );
    expect(found.get('css-opacity')).toEqual([5, 8]);
    expect(found.get('html-p')).toEqual([1, 7]);
    expect(found.get('css-selector-class')).toEqual([4]);
  });

  it('does not take text, comments, scripts or addresses for features', () => {
    const found = findFeatures(
      '<p>display:flex 10vw .a.b {}</p><!-- <video> --><script>"<audio>"</script><p style="background: url(data:image/png;base64,10vw/a;display:flex)">',
    );
    for (const slug of ['css-display-flex', 'css-unit-vw', 'html-video', 'html-audio', 'css-selector-class'])
      expect(found.has(slug), slug).toBe(false);
    expect(found.has('image-base64')).toBe(true);
  });

  it('knows a picture inside the email by its type', () => {
    expect(findFeatures('<img src="cid:logo">', new Map([['logo', 'image/webp']])).has('image-webp')).toBe(true);
    expect(findFeatures('<img src="cid:logo">').has('image-webp')).toBe(false);
  });

  it('reads broken and hostile HTML quickly', () => {
    const pieces = [
      '<',
      '<a b="',
      '<style>',
      '<style>a{',
      "<p style='",
      '<!--',
      '<p a=',
      'a{b:url(',
      '<p style="x:url(',
      '<p style="width:1111',
      '/*',
      '<p ',
    ];
    for (const piece of pieces) {
      const started = performance.now();
      findFeatures(piece.repeat(500_000 / piece.length));
      expect(performance.now() - started, piece).toBeLessThan(3000);
    }
  }, 60_000);
});

describe('what mail apps support', () => {
  it('counts every answer once and lists the apps that miss something', () => {
    const { shares, issues } = report('<video></video>');
    const letters = (table.features as any)['html-video'].support as string;
    const known = [...letters].filter((c) => c !== 'u').length;
    expect(shares!.yes).toBeCloseTo([...letters].filter((c) => c === 'y').length / known);
    expect(shares!.yes + shares!.partly + shares!.no).toBeCloseTo(1);
    expect(issues.map((i) => i.title)).toEqual(['<video> element']);
    expect(issues[0]!.apps).toHaveLength([...letters].filter((c) => c === 'a' || c === 'n').length);
  });

  it('counts only the chosen apps', () => {
    const gmail = supportReport(findFeatures('<style>a:hover{color:red}</style>'), ['Gmail'], ['mobile']);
    const names = gmail.issues.flatMap((i) => i.apps.map((a) => a.name));
    expect(names.length).toBeGreaterThan(0);
    expect(names.every((n) => /^Gmail (?:iOS|Android)$/.test(n))).toBe(true);
    expect(report('<p>a</p>', []).shares).toBeNull();
    expect(report('no markup').shares).toBeNull();
  });

  it('explains each numbered note and says how old the table is', () => {
    for (const { apps, notes } of report(EVERYTHING).issues) {
      const listed = new Set(notes.map(([n]) => Number(n)));
      for (const n of apps.flatMap((a) => a.notes)) expect(listed.has(n)).toBe(true);
    }
    expect(table.updated).toMatch(/^\d{4}-\d\d-\d\d$/);
    expect(table.licence).toContain('MIT License');
    expect(MAIL_APPS.every((a) => every.includes(a.platform))).toBe(true);
  });

  it('says 100% only when nothing is missing', () => {
    expect([percent(1), percent(0.999), percent(0.861), percent(0)]).toEqual(['100%', '99%', '86%', '0%']);
  });
});
