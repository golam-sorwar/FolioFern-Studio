/** Plain words for the steps of a recipe. */
import type { Operation } from '@/bindings/Operation';
import { bytes } from './format';
const names: Partial<Record<Operation['op'], string>> = {
  orient: 'Turn upright',
  'pick-page': 'Use another page of the file',
  'picture-overlay': 'Add a picture over or behind',
  'straighten-page': 'Straighten the photographed page',
  'clean-page': 'Clean up the scan',
  'tidy-page': 'Put a scanned page in order',
  'shape-overlay': 'Draw a shape',
  'form-data': 'Save form data',
  'sign-pdf': 'Sign with a certificate',
  'archive-pdf': 'Make an archive copy',
  'ocr-data': 'Read text from scans',
  'stamp-image': 'Add a picture to pages',
  'print-sheets': 'Lay out for printing',
  'export-comments': 'Save comments',
  'import-comments': 'Add comments from a file',
  'compare-report': 'Report differences',
  'access-report': 'List reading problems',
  'add-tags': 'Make a reading structure',
  'fix-tag': 'Correct the reading structure',
  'add-contents': 'Add a contents page',
  'set-destination': 'Name a place',
  'set-page-box': 'Set a page box',
  translate: 'Translate',
  'find-passages': 'Find passages for a question',
  restore: 'Enlarge or clean with a local model',
  'n-up': 'Several pages per sheet',
  density: 'Set print resolution',
  obscure: 'Hide areas',
  flip: 'Mirror',
  canvas: 'Set canvas',
  'extract-images': 'Extract pictures',
  assemble: 'Merge',
  'pdf-to-text': 'Convert to text',
  'pdf-to-docx': 'Convert to Word',
  'pdf-to-xlsx': 'Convert to Excel',
  'pdf-to-csv': 'Convert to CSV',
  'pdf-to-pptx': 'Convert to PowerPoint',
  'pdf-to-html': 'Convert to HTML',
  'pdf-to-markdown': 'Convert to Markdown',
  'office-to-pdf': 'Convert to PDF',
  'markup-to-pdf': 'Convert to PDF',
  'publish-markdown': 'Convert Markdown',
  'grayscale-pdf': 'Make greyscale',
  sanitise: 'Remove hidden data',
  'fill-from-data': 'Fill one copy per row',
  'order-fields': 'Order the fields',
  'repair-pdf': 'Repair',
  ocr: 'Recognise text',
  'pdf-info': 'Set details',
};
/** A limit one byte short of a round size was asked for as “below”. */
const limit = (n: number) => ((n + 1) % 1000 === 0 ? `below ${bytes(n + 1)}` : `to at most ${bytes(n)}`);
const languageOf = (code: string): string => {
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(code.split('_')[0]!) ?? code;
  } catch {
    return code;
  }
};
export const formatName: Record<string, string> = {
  jpeg: 'JPG',
  png: 'PNG',
  webp: 'WebP',
  avif: 'AVIF',
  tiff: 'TIFF',
  bmp: 'BMP',
  gif: 'GIF',
  ico: 'ICO',
};
export function describe(o: Operation): string {
  switch (o.op) {
    case 'resize':
      return o.percent
        ? `Resize to ${o.percent}%`
        : o.longest
          ? `Longest side ${o.longest} px`
          : o.width && o.height
            ? `Resize to ${o.width} × ${o.height} px`
            : `Resize to ${o.width ? `${o.width} px wide` : `${o.height} px high`}`;
    case 'encode':
      return `Save as ${formatName[o.format] ?? o.format}${o.lossless ? ', lossless' : o.maxBytes ? `, ${limit(o.maxBytes)}` : o.quality ? `, quality ${o.quality}` : ''}`;
    case 'rotate':
      return `Rotate ${o.degrees}°`;
    case 'adjust':
      return 'Adjust light and colour';
    case 'text-overlay':
      return `Add “${o.text}”`;
    case 'metadata':
      return o.policy === 'preserve'
        ? 'Keep photo details'
        : o.policy === 'keep-date'
          ? 'Keep only the capture date'
          : 'Remove personal details';
    case 'compress-pdf':
      if (o.preset === 'reconstruct') return 'Rebuild pages as images (removes searchable text and links)';
      return o.maxBytes
        ? `Compress ${limit(o.maxBytes)}`
        : `Compress for ${{ print: 'printing', screen: 'screens', smallest: 'smallest size', lossless: 'no quality loss', high: 'high quality', email: 'email', scan: 'scanned pages' }[o.preset]}`;
    case 'render-pages':
      return `Pages to ${formatName[o.format] ?? o.format}, ${o.dpi} DPI`;
    case 'keep-pages':
      return `Keep pages ${o.pages}`;
    case 'delete-pages':
      return `Remove pages ${o.pages}`;
    case 'rotate-pages':
      return o.pages === 'all' ? `Turn every page ${o.degrees}°` : `Turn pages ${o.pages} by ${o.degrees}°`;
    case 'crop-to-ratio':
      return `Crop to the shape ${o.width} to ${o.height}`;
    case 'ocr':
      return `Recognise text in ${o.languages.map(languageOf).join(' and ')}`;
    case 'stamp':
      return `Add “${o.text}”`;
    default: {
      const n = names[o.op] ?? o.op.replaceAll('-', ' ');
      return n.charAt(0).toUpperCase() + n.slice(1);
    }
  }
}
