import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import type { MdDrawing } from '@/bindings/MdDrawing';
import DrawingView from '@/components/DrawingView.vue';

const good: MdDrawing = {
  svg: '<svg xmlns="http://www.w3.org/2000/svg"><title>A & B</title></svg>',
  w: 200,
  h: 100,
  alt: 'Chart: Books',
  notes: [{ line: 3, column: 4, message: 'row 2: “x” is missing' }],
  table: [
    ['Day', 'Books'],
    ['Mon', '28'],
  ],
  spots: [{ x: 50, y: 25, w: 20, h: 10, words: 'Mon: 28' }],
  stale: false,
  trouble: null,
};

it('shows a drawing as a picture with its description, hints and numbers', async () => {
  const w = mount(DrawingView, { props: { drawing: good } }),
    img = w.get('img');
  expect(img.attributes('alt')).toBe('Chart: Books');
  expect(decodeURIComponent(img.attributes('src')!)).toBe(`data:image/svg+xml;charset=utf-8,${good.svg}`);
  expect(w.find('svg').exists()).toBe(false);
  expect(w.get('.sheet span').attributes('style')).toContain('left: 25%');
  expect(w.find('table').exists()).toBe(false);
  await w.get('[aria-expanded]').trigger('click');
  expect(w.findAll('td').map((c) => c.text())).toEqual(['Mon', '28']);
  await w.get('.notes button').trigger('click');
  expect(w.emitted('show')).toEqual([[good.notes[0]]]);
});
it('says that an old drawing is out of date and where the mistake is', () => {
  const trouble = { line: 0, column: 9, message: '“]” is missing' },
    old = mount(DrawingView, { props: { drawing: { ...good, stale: true, trouble } } });
  expect(old.get('[role=alert]').text()).toBe('Line 1 of the source, column 10: “]” is missing');
  expect(old.text()).toContain('out of date');
  const there = mount(DrawingView, { props: { drawing: { ...good, trouble }, where: (n) => [n.line + 20, n.column + 2] } });
  expect(there.get('[role=alert]').text()).toBe('Line 21, column 12: “]” is missing');
  expect(there.get('.notes button').text()).toBe('Line 24, column 7');
  const none = mount(DrawingView, { props: { drawing: { ...good, svg: '', table: [], notes: [], spots: [], trouble } } });
  expect(none.find('img').exists()).toBe(false);
});
