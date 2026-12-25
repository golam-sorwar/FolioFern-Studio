<script setup lang="ts">
/** The input files of a tool: add, reorder, remove, and see problems inline. */
import { computed, onUnmounted, ref, watch } from 'vue';
import type { Kind } from '@/bindings/Kind';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { useVisible } from '@/lib/shortcuts';
import { bytes, explain, plural } from '@/lib/format';
import { useSome } from '@/lib/some';
import { dropped, identify, notify, report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import FileThumb from './FileThumb.vue';
const props = withDefaults(
  defineProps<{ kinds: Kind[]; many?: boolean; ordered?: boolean; folder?: boolean; title?: string }>(),
  { title: '' },
);
const files = defineModel<OpenedFile[]>({ required: true });
const rows = useSome(files, 'end');
const emit = defineEmits<{ added: [OpenedFile[]]; picked: [HTMLElement] }>();
const over = ref(false),
  drag = ref(-1),
  loading = ref(0);
const words: Record<Kind, string> = {
  pdf: 'PDFs',
  image: 'images',
  document: 'documents',
  file: 'files',
  media: 'video or audio',
};
const what = computed(() => props.kinds.map((k) => words[k]).join(' or ') || 'files');
const type = (f: OpenedFile): Kind | null => (f.info ? f.info.type : null);

async function add(list: OpenedFile[], trigger?: HTMLElement) {
  if (!list.length) return;
  const wrong: string[] = [],
    taken = props.many ? list : list.slice(0, 1);
  const good: OpenedFile[] = [];
  loading.value++;
  try {
    for (const raw of taken) {
      // Large folders are listed at once; each file is read when its turn comes.
      const f = taken.length > 40 ? raw : await identify(raw),
        k = type(f);
      if (k && props.kinds.length && !props.kinds.includes(k)) wrong.push(f.name);
      else good.push(f);
    }
    files.value = props.many ? [...files.value, ...good] : good.length ? good : files.value;
    if (wrong.length)
      notify(
        wrong.length === 1 ? `${wrong[0]} wasn’t added` : `${plural(wrong.length, 'file')} weren’t added`,
        `This tool works with ${what.value}.`,
        'error',
      );
    if (good.length) {
      emit('added', good);
      if (trigger) emit('picked', trigger);
    }
  } catch (e) {
    report(e);
  } finally {
    loading.value--;
  }
}
async function pick(event?: Event) {
  const trigger = event?.currentTarget;
  try {
    await add(
      await call('pickFiles', { many: !!props.many, kinds: props.kinds }),
      trigger instanceof HTMLElement && document.activeElement === trigger ? trigger : undefined,
    );
  } catch (e) {
    report(e);
  }
}
async function pickFolder() {
  try {
    await add(await call('pickInputFolder', { recursive: true }));
  } catch (e) {
    report(e);
  }
}
async function unlock(i: number) {
  const f = files.value[i];
  if (f) files.value = files.value.with(i, await identify({ ...f, info: null, error: null }));
}
function remove(i: number) {
  files.value = files.value.toSpliced(i, 1);
}
function move(from: number, to: number) {
  const f = files.value[from];
  if (!f || to < 0 || to >= files.value.length) return;
  files.value = files.value.toSpliced(from, 1).toSpliced(to, 0, f);
}
function facts(f: OpenedFile) {
  const i = f.info,
    size = bytes(f.bytes);
  if (i?.type === 'pdf') return `${plural(i.pages.length, 'page')}, ${size}`;
  if (i?.type === 'media')
    return [
      i.details.codec.toUpperCase(),
      i.details.width ? i.details.width + ' × ' + i.details.height : '',
      Math.round(i.details.duration) + ' s',
      size,
    ]
      .filter(Boolean)
      .join(' · ');
  if (i?.type === 'image') return `${i.width} × ${i.height}, ${size}`;
  return size;
}
const leave = () => {
  if (dropped.value === add) dropped.value = null;
};
watch(
  useVisible(),
  (on) => {
    if (on) dropped.value = add;
    else leave();
  },
  { immediate: true },
);
onUnmounted(leave);
defineExpose({ add, pick });
</script>
<template>
  <section
    class="files"
    :class="{ over, empty: !files.length }"
    aria-label="Files"
    @dragenter="over = true"
    @dragover.prevent="over = true"
    @dragleave.self="over = false"
    @drop.prevent="over = false"
  >
    <div v-if="!files.length" class="blank">
      <span class="art"><AppIcon :name="kinds[0] === 'image' ? 'image' : 'page'" :size="34" /></span>
      <h2>{{ title || `Add ${what}` }}</h2>
      <p class="muted">Drop them here or choose from your computer. Your originals are never changed.</p>
      <div class="row centre">
        <button type="button" class="btn primary big" :disabled="loading > 0" @click="pick">
          Choose {{ many ? 'files' : 'a file' }}</button
        ><button v-if="folder" type="button" class="btn big" @click="pickFolder">Choose a folder</button>
      </div>
    </div>
    <template v-else>
      <header class="row">
        <h2 class="grow">{{ plural(files.length, 'file') }}</h2>
        <button v-if="many" type="button" class="btn" @click="pick"><AppIcon name="plus" :size="16" />Add files</button
        ><button v-if="folder" type="button" class="btn" @click="pickFolder">Add folder</button
        ><button v-if="!many" type="button" class="btn" @click="pick">Choose another</button
        ><button v-else-if="files.length > 1" type="button" class="btn quiet" @click="files = []">Clear</button>
      </header>
      <p v-if="ordered && files.length > 1" class="muted order">Files are used from top to bottom. Drag to change the order.</p>
      <ul class="list scroll">
        <li
          v-for="(f, i) in rows"
          :key="f.handle || i"
          :draggable="ordered"
          :class="{ lifted: drag === i }"
          @dragstart="drag = i"
          @dragend="drag = -1"
          @dragover.prevent
          @drop.stop.prevent="
            move(drag, i);
            drag = -1;
          "
        >
          <AppIcon v-if="ordered" name="drag" class="grip" />
          <FileThumb :handle="f.handle" :name="f.name" />
          <div class="grow">
            <div class="clip name" :title="f.name">{{ f.name }}</div>
            <div v-if="f.error" class="bad">
              {{ explain(f.error).title }}.
              <button
                v-if="f.error.code === 'passwordRequired' || f.error.code === 'wrongPassword'"
                type="button"
                class="link"
                @click="unlock(i)"
              >
                Enter password</button
              ><template v-else>{{ explain(f.error).next }}</template>
            </div>
            <div v-else class="muted num facts">
              {{ facts(f) }}<span v-if="f.info?.type === 'pdf' && f.info.signed" class="badge">Signed</span
              ><span v-if="f.info?.type === 'pdf' && f.info.encrypted" class="badge">Protected</span
              ><span v-if="f.info?.type === 'image' && f.info.hasGps" class="badge warn">Contains location</span>
            </div>
          </div>
          <slot name="row" :file="f" :index="i" />
          <template v-if="ordered && files.length > 1"
            ><button type="button" class="icon-btn" :disabled="i === 0" :aria-label="`Move ${f.name} up`" @click="move(i, i - 1)">
              <AppIcon name="up" :size="17" /></button
            ><button
              type="button"
              class="icon-btn"
              :disabled="i === files.length - 1"
              :aria-label="`Move ${f.name} down`"
              @click="move(i, i + 1)"
            >
              <AppIcon name="down" :size="17" /></button
          ></template>
          <button
            type="button"
            class="icon-btn"
            :aria-label="`Remove ${f.name}`"
            title="Remove from this list"
            @click="remove(i)"
          >
            <AppIcon name="close" :size="17" />
          </button>
        </li>
        <li v-if="rows.length < files.length" ref="end" class="more muted" aria-hidden="true">
          {{ plural(files.length - rows.length, 'more file') }}
        </li>
      </ul>
    </template>
  </section>
</template>
<style scoped>
.files {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
  padding: 18px;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  transition:
    border-color var(--fast),
    background var(--fast);
}
.files.empty {
  flex: 1;
  display: grid;
  place-items: center;
  border: 1.5px dashed var(--line-strong);
  background: color-mix(in srgb, var(--panel) 60%, transparent);
}
.over {
  border-color: var(--action) !important;
  background: var(--tint) !important;
}
.blank {
  display: grid;
  justify-items: center;
  gap: 10px;
  text-align: center;
  max-width: 380px;
  padding: 28px 12px;
}
.art {
  display: grid;
  place-items: center;
  width: 72px;
  height: 72px;
  border-radius: 20px;
  background: var(--tint);
  color: var(--action);
  margin-bottom: 4px;
}
.centre {
  justify-content: center;
  margin-top: 8px;
  flex-wrap: wrap;
}
.order {
  font-size: 13px;
  margin-top: -6px;
}
.list {
  display: grid;
  gap: 2px;
  align-content: start;
  min-height: 0;
  margin: 0 -8px;
}
li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: var(--r);
  content-visibility: auto;
  contain-intrinsic-size: 58px;
}
li:hover {
  background: var(--sunken);
}
li.lifted {
  opacity: 0.45;
}
.grip {
  color: var(--faint);
  margin-right: -6px;
}
.name {
  font-weight: 550;
}
.facts {
  display: flex;
  gap: 8px;
  align-items: center;
  font-size: 13px;
}
</style>
