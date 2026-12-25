import { flushPromises, mount, shallowMount } from '@vue/test-utils';
import { afterEach, expect, it } from 'vitest';
import App from '@/App.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { activeId, closing, jobs, show, tabs, unsaved } from '@/lib/store';

afterEach(() => {
  activeId.value = 'home';
  tabs.splice(1);
  closing.value = null;
  unsaved.clear();
});

it('includes the visible Batch label and job count in its accessible name', () => {
  jobs.set('working', { job: 'working', state: 'running', items: [] });
  const w = shallowMount(App);
  try {
    const button = w.get('button[aria-label^="Batch"]');
    expect(button.attributes('aria-label')).toBe('Batch 1 running');
    expect(button.get('.count').text()).toBe('1');
  } finally {
    w.unmount();
    jobs.delete('working');
  }
});

it('keeps focus between visible enabled native and custom stops', async () => {
  const w = mount(ModalDialog, {
    attachTo: document.body,
    props: { title: 'Confirm' },
    slots: {
      default: `<select disabled autofocus></select>
      <button tabindex="-1">Skip</button>
      <div hidden><button>Hidden</button></div>
      <div tabindex="0" id="start">Preview</div>
      <button id="end">Cancel</button>
      <div inert><button>Inert</button></div>
      <textarea disabled></textarea>`,
    },
  });
  try {
    expect(document.activeElement?.id).toBe('start');
    await w.get('#start').trigger('keydown', { key: 'Tab', shiftKey: true });
    expect(document.activeElement?.id).toBe('end');
    await w.get('#end').trigger('keydown', { key: 'Tab' });
    expect(document.activeElement?.id).toBe('start');
  } finally {
    w.unmount();
  }
});

it('focuses an empty dialog and lets only the front dialog dismiss', async () => {
  const front = () => mount(ModalDialog, { attachTo: document.body, props: { title: 'Question' } });
  const first = front();
  const next = front();
  try {
    expect(document.activeElement).toBe(next.get('.dialog').element);
    await first.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(first.emitted('close')).toBeUndefined();
    await next.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(next.emitted('close')).toHaveLength(1);
  } finally {
    next.unmount();
    first.unmount();
  }
});

it('names duplicate work items, preserves keyboard switching and focuses the surviving neighbour after a close', async () => {
  for (let i = 0; i < 12; i++)
    tabs.push({ id: 't' + i, kind: 'tool', title: i < 2 ? 'Merge' : 'Work ' + i, tool: 'merge', files: [] });
  unsaved.set('t1', () => true);
  const w = shallowMount(App, { attachTo: document.body, global: { stubs: { ModalDialog: false } } });
  try {
    const nav = w.get('nav[aria-label="Open work"]');
    expect(nav.find('[aria-current]').exists()).toBe(false);
    const entries = () => nav.findAll<HTMLButtonElement>('.tab > button:first-child');
    const closes = () => nav.findAll<HTMLButtonElement>('.tab > button.x');
    expect(entries()[0]!.text()).toContain('1 of 2');
    expect(entries()[1]!.text()).toContain('2 of 2');
    expect(closes()[0]!.attributes('aria-label')).not.toBe(closes()[1]!.attributes('aria-label'));
    entries()[1]!.element.focus();
    await entries()[1]!.trigger('click');
    await flushPromises();
    expect(entries()[1]!.attributes('aria-current')).toBe('page');
    expect(document.activeElement).toBe(entries()[1]!.element);
    closes()[1]!.element.focus();
    await closes()[1]!.trigger('click');
    await w.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(document.activeElement).toBe(closes()[1]!.element);
    await closes()[1]!.trigger('click');
    await w.get('.dialog .danger').trigger('click');
    await flushPromises();
    expect(document.activeElement).toBe(entries()[1]!.element);
    expect(entries()[1]!.text()).toContain('Work 2');
    show('tools');
    await flushPromises();
    expect(document.activeElement?.id).toBe('main');
    expect(nav.find('[aria-current]').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('returns to main on the last close and leaves explicit destination focus alone', async () => {
  tabs.push({ id: 'merge', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });
  activeId.value = 'merge';
  const w = shallowMount(App, { attachTo: document.body });
  try {
    await w.get('.tab .x').trigger('click');
    await flushPromises();
    expect(document.activeElement?.id).toBe('main');
    show('tools');
    await w.vm.$nextTick();
    const input = w.get('main').element.appendChild(document.createElement('input'));
    input.focus();
    await flushPromises();
    expect(document.activeElement).toBe(input);
  } finally {
    w.unmount();
  }
});
