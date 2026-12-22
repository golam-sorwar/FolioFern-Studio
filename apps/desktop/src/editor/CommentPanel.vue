<script setup lang="ts">
/** All comments of the document with their answers and decisions. */
import { computed, inject, ref, watch } from 'vue';
import type { AnnotationInfo } from '@/bindings/AnnotationInfo';
import type { CommentFormat } from '@/bindings/CommentFormat';
import type { ReviewStatus } from '@/bindings/ReviewStatus';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { exportOnce } from '@/lib/candidate';
import { useDetails } from '@/lib/details';
import { editorKey } from '@/lib/editor';
import { plural, stem } from '@/lib/format';
import { report, saveSettings, settings } from '@/lib/store';
const ed = inject(editorKey)!,
  list = useDetails(ed, 'comments'),
  query = ref(''),
  who = ref(''),
  state = ref<ReviewStatus | ''>(''),
  open = ref(''),
  answer = ref(''),
  name = ref(settings.author);
const kinds: Record<string, string> = {
  Text: 'Note',
  FreeText: 'Text box',
  StrikeOut: 'Struck out',
  Squiggly: 'Wavy line',
  Ink: 'Drawing',
  Square: 'Box',
  Circle: 'Ellipse',
};
const states: Record<ReviewStatus, string> = {
  none: 'Open',
  accepted: 'Accepted',
  rejected: 'Rejected',
  cancelled: 'Cancelled',
  completed: 'Completed',
};
const all = computed(() => list.value?.comments ?? []),
  authors = computed(() => [...new Set(all.value.map((a) => a.author).filter(Boolean))].sort());
const key = (a: AnnotationInfo) => `${a.page}/${a.index}`;
interface Thread {
  first: AnnotationInfo;
  replies: AnnotationInfo[];
}
const threads = computed<Thread[]>(() => {
  const of = (a: AnnotationInfo): AnnotationInfo[] =>
    all.value.filter((r) => r.page === a.page && r.replyTo === a.index && r !== a).flatMap((r) => [r, ...of(r)]);
  return all.value.filter((a) => a.replyTo === null).map((first) => ({ first, replies: of(first) }));
});
const shown = computed(() => {
  const q = query.value.trim().toLowerCase();
  return threads.value.filter(({ first, replies }) => {
    const every = [first, ...replies];
    return (
      (!state.value || first.status === state.value) &&
      (!who.value || every.some((a) => a.author === who.value)) &&
      (!q || every.some((a) => `${a.contents} ${a.author}`.toLowerCase().includes(q)))
    );
  });
});
function choose(a: AnnotationInfo) {
  open.value = open.value === key(a) ? '' : key(a);
  answer.value = '';
  ed.goTo(a.page, Math.max(0, a.area.y - 120));
  ed.picked.value = { page: a.page, type: 'annotation', index: a.index };
}
watch(ed.picked, (p) => {
  if (p?.type === 'annotation') open.value = `${p.page}/${p.index}`;
});
async function reply(a: AnnotationInfo) {
  const contents = answer.value.trim();
  if (contents && (await ed.edit({ op: 'reply-annotation', page: a.page, index: a.index, contents, author: ed.author() })))
    answer.value = '';
}
const decide = (a: AnnotationInfo, status: ReviewStatus) =>
  void ed.edit({ op: 'set-annotation-status', page: a.page, index: a.index, status, author: ed.author() });
function rename() {
  const n = name.value.trim();
  if (n && n !== settings.author) void saveSettings({ author: n });
  else name.value = settings.author;
}
const formats: [CommentFormat, string, string][] = [
  ['pdf', 'Summary as PDF', 'pdf'],
  ['csv', 'List as CSV', 'csv'],
  ['markdown', 'Text with headings', 'md'],
  ['xfdf', 'XFDF for other programs', 'xfdf'],
];
async function save(e: Event) {
  const box = e.target as HTMLSelectElement,
    f = formats.find((x) => x[0] === box.value);
  box.value = '';
  if (f && (await ed.settle()))
    await exportOnce(ed.id, [{ op: 'export-comments', format: f[0] }], `${stem(ed.tab.file.name)}-comments.${f[2]}`);
}
async function load() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['file'] }))[0];
    if (f?.handle) await ed.edit({ op: 'import-comments', input: 1 }, [f.handle]);
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <section class="stack" aria-label="All comments">
    <h3>All comments</h3>
    <template v-if="threads.length">
      <input v-model="query" class="input" aria-label="Find in comments" placeholder="Find in comments" />
      <div class="two">
        <select v-model="state" class="select" aria-label="Show by decision">
          <option value="">All decisions</option>
          <option v-for="(label, s) in states" :key="s" :value="s">{{ label }}</option></select
        ><select v-model="who" class="select" aria-label="Show by person">
          <option value="">Everyone</option>
          <option v-for="a in authors" :key="a">{{ a }}</option>
        </select>
      </div>
      <p class="hint" role="status">{{ shown.length }} of {{ plural(threads.length, 'comment') }}</p>
      <ul class="list">
        <li v-for="{ first: a, replies } in shown" :key="key(a)" :class="{ on: open === key(a) }">
          <button type="button" class="head" :aria-expanded="open === key(a)" @click="choose(a)">
            <span class="top"
              ><i class="dot" :style="{ background: a.colour || 'var(--muted)' }" /><strong class="clip">{{
                a.author || 'No name'
              }}</strong
              ><span class="muted num">p. {{ a.page + 1 }}</span></span
            ><span class="said" :class="{ muted: !a.contents }">{{ a.contents || (kinds[a.kind] ?? a.kind) }}</span
            ><span v-if="a.status !== 'none' || replies.length" class="hint"
              >{{ a.status !== 'none' ? `${states[a.status]}${a.statusBy ? ` by ${a.statusBy}` : ''}` : '' }}
              {{ replies.length ? plural(replies.length, 'reply', 'replies') : '' }}</span
            >
          </button>
          <div v-if="open === key(a)" class="more stack">
            <p v-if="a.modified" class="hint num">{{ kinds[a.kind] ?? a.kind }}, {{ a.modified }}</p>
            <div v-for="r in replies" :key="r.index" class="reply">
              <strong>{{ r.author || 'No name' }}</strong>
              <p class="selectable">{{ r.contents }}</p>
              <button
                type="button"
                class="link"
                :disabled="ed.busy.value"
                :aria-label="`Delete the reply of ${r.author || 'no name'}`"
                @click="ed.edit({ op: 'delete-annotation', page: r.page, index: r.index })"
              >
                Delete
              </button>
            </div>
            <form class="stack" @submit.prevent="reply(a)">
              <textarea v-model="answer" class="input" rows="2" aria-label="Reply" placeholder="Reply" />
              <button type="submit" class="btn" :disabled="ed.busy.value || !answer.trim()">Reply</button>
            </form>
            <label class="field"
              ><span class="label">Decision</span
              ><select
                class="select"
                aria-label="Decision"
                :value="a.status"
                :disabled="ed.busy.value"
                @change="decide(a, ($event.target as HTMLSelectElement).value as ReviewStatus)"
              >
                <option v-for="(label, s) in states" :key="s" :value="s">{{ label }}</option>
              </select></label
            >
          </div>
        </li>
      </ul>
    </template>
    <p v-else class="muted">{{ list ? 'No comments yet.' : 'Reading…' }}</p>
    <label class="field"
      ><span class="label">Your name on new comments</span
      ><input v-model="name" class="input" maxlength="80" autocomplete="off" @change="rename"
    /></label>
    <div class="two">
      <select class="select" aria-label="Export comments" :disabled="!threads.length || ed.busy.value" @change="save">
        <option value="">Export…</option>
        <option v-for="[f, label] in formats" :key="f" :value="f">{{ label }}</option></select
      ><button type="button" class="btn" :disabled="ed.busy.value" @click="load">
        <AppIcon name="open" :size="16" />Import…
      </button>
    </div>
  </section>
</template>
<style scoped>
.stack {
  gap: 10px;
}
.two {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.list {
  display: grid;
  gap: 4px;
  margin: 0 -8px;
}
.list li {
  border-radius: var(--r);
}
.list li.on {
  background: var(--sunken);
}
.head {
  display: grid;
  gap: 2px;
  width: 100%;
  padding: 8px;
  text-align: left;
  font-size: 13px;
  border-radius: var(--r);
}
.head:hover {
  background: var(--sunken);
}
.top {
  display: flex;
  align-items: center;
  gap: 7px;
}
.top strong {
  flex: 1;
}
.dot {
  flex: none;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  box-shadow: 0 0 0 1px rgb(0 0 0 / 0.2);
}
.said {
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow-wrap: anywhere;
}
.more {
  padding: 0 8px 10px;
}
.reply {
  padding-left: 10px;
  border-left: 2px solid var(--line-strong);
  font-size: 13px;
  overflow-wrap: anywhere;
}
</style>
