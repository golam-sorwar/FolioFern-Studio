import { flushPromises, mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import FileList from '@/components/FileList.vue';
import { notices } from '@/lib/store';

it('marks a file that was not added as a problem, not as done', async () => {
  const list = mount(FileList, { props: { modelValue: [], kinds: ['pdf'] } });
  await list.vm.add([
    {
      handle: '',
      revision: '',
      name: 'photo.png',
      bytes: 4,
      error: null,
      info: { type: 'document', format: 'txt', parts: null },
    },
  ]);
  await flushPromises();
  expect(notices.at(-1)?.title).toContain('wasn’t added');
  expect(notices.at(-1)?.tone).toBe('error');
  list.unmount();
});
