import { match, ok, strictEqual } from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const read = (file) => readFileSync(file, 'utf8');
const pins = JSON.parse(read('packaging/engines.json'));

test('the inventory lists the pinned PDFium build and uses text for every version', () => {
  const { components } = JSON.parse(read('sbom.cdx.json'));
  strictEqual(components.find((item) => item.name === 'PDFium').version, String(pins.pdfium.build));
  for (const item of components) ok(typeof item.version === 'string' && item.version.length > 0, item.name);
});

test('the notices identify the bundled OCR engine and its licence', () => {
  const notices = read('THIRD_PARTY_NOTICES.md');
  match(notices.split('| Component |')[0], /include Tesseract and its language data/);
  const row = notices.split('\n').find((line) => line.startsWith('| [Tesseract]'));
  ok(row?.endsWith(`| ${pins.tesseract.version} | ${pins.tesseract.license} |`));
  ok(notices.includes('engines/LICENSE-tesseract'));
});
