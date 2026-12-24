import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { compileStyle, parse } from 'vue/compiler-sfc';
import { describe, expect, it } from 'vitest';

const file = resolve(__dirname, '../src/components/AmbientBackdrop.vue');
const source = parse(readFileSync(file, 'utf8')).descriptor.styles[0]!.content;
const css = compileStyle({ source, filename: file, id: 'data-v-test', scoped: true }).code.replace(/\/\*[\s\S]*?\*\//g, '');
const selectors = [...css.matchAll(/([^{}]+)\{/g)].map((m) => m[1]!.trim());

describe('the shapes behind the pages', () => {
  it('never styles the page itself', () => {
    // A rule on the root element alone would hide or change the whole application.
    expect(selectors.filter((s) => /^:root(\[[^\]]*\]|:not\([^)]*\))*$/.test(s))).toEqual([]);
    expect(css).toMatch(/:root\[data-theme='contrast'\] \.ambient\s*\{\s*display: none/);
  });
  it('holds still unless more movement was asked for', () => {
    expect(css).toMatch(/:root:not\(\[data-motion='full'\]\) \.ambient \*\s*\{\s*animation: none !important/);
  });
});
