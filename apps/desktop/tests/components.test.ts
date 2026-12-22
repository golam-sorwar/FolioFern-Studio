import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import { nextTick } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';

describe('NumberInput', () => {
  it('accepts commas, reports empty and steps with the arrow keys', async () => {
    const w = mount(NumberInput, {
        props: {
          modelValue: 10,
          label: 'Width',
          max: 12,
          'onUpdate:modelValue': (v: number | null) => w.setProps({ modelValue: v }),
        },
      }),
      i = w.get('input');
    await i.setValue('2,5');
    expect(w.props('modelValue')).toBe(2.5);
    await i.setValue('');
    expect(w.props('modelValue')).toBeNull();
    await i.setValue('11');
    await i.trigger('keydown', { key: 'ArrowUp' });
    await i.trigger('keydown', { key: 'ArrowUp' });
    expect(w.props('modelValue')).toBe(12);
    expect(i.attributes('aria-label')).toBe('Width');
  });
});
describe('SegmentedControl', () => {
  it('is one tab stop and moves with the arrow keys', async () => {
    const w = mount(SegmentedControl, {
      attachTo: document.body,
      props: {
        modelValue: 'a',
        label: 'Fit',
        options: [
          { value: 'a', label: 'A' },
          { value: 'b', label: 'B' },
        ],
        'onUpdate:modelValue': (v: string) => w.setProps({ modelValue: v }),
      },
    });
    expect(w.findAll('[tabindex="0"]')).toHaveLength(1);
    await w.get('[role=radiogroup]').trigger('keydown', { key: 'ArrowLeft' });
    expect(w.props('modelValue')).toBe('b');
    expect(document.activeElement?.textContent).toContain('B');
    w.unmount();
  });
});
describe('SizeLimit', () => {
  it('shows and reports whole bytes', async () => {
    const w = mount(SizeLimit, {
      props: {
        modelValue: 200_000,
        label: 'Largest file',
        'onUpdate:modelValue': (v: number | null) => w.setProps({ modelValue: v }),
      },
    });
    await w.get('select').setValue('KiB');
    expect(w.props('modelValue')).toBe(204_800);
    expect(w.text()).toContain('204,800 bytes');
    // "Under" a size is one byte less than "at most" that size.
    await w.findAll('select')[1]!.setValue('under');
    expect(w.props('modelValue')).toBe(204_799);
    await w.get('select').setValue('GB');
    expect(w.props('modelValue')).toBe(199_999_999_999);
  });
});
describe('ModalDialog', () => {
  it('takes focus, keeps it and gives it back', async () => {
    const opener = document.body.appendChild(document.createElement('button'));
    opener.focus();
    const w = mount(ModalDialog, {
      attachTo: document.body,
      props: { title: 'Sure?' },
      slots: { default: '<button id="one">1</button><button id="two">2</button>' },
    });
    await nextTick();
    expect(document.activeElement?.id).toBe('one');
    await w.get('#one').trigger('keydown', { key: 'Tab', shiftKey: true });
    expect(document.activeElement?.id).toBe('two');
    await w.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(w.emitted('close')).toHaveLength(1);
    w.unmount();
    expect(document.activeElement).toBe(opener);
  });
});
