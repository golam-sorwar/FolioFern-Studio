<script setup lang="ts">
/** Builds a form: suggested and drawn fields, their order, their help text, and what they calculate or accept. */
import { computed, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { FieldKind } from '@/bindings/FieldKind';
import type { FieldRule } from '@/bindings/FieldRule';
import type { FormField } from '@/bindings/FormField';
import type { NewField } from '@/bindings/NewField';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Reckon } from '@/bindings/Reckon';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import FileList from '@/components/FileList.vue';
import NumberInput from '@/components/NumberInput.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { useJob } from '@/lib/job';
import { notify, report } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
interface Item extends Required<Omit<NewField, 'rule'>> {
  key: number;
  /** The field of the document this stands for. */
  was: FormField | null;
  rule: FieldRule;
}
const kinds: [FieldKind, string, number, number][] = [
  ['text', 'Text', 180, 20],
  ['multiline', 'Several lines', 240, 70],
  ['date', 'Date', 110, 20],
  ['checkbox', 'Checkbox', 14, 14],
  ['radio', 'One of several', 120, 60],
  ['dropdown', 'Drop-down', 160, 20],
  ['list', 'List', 160, 60],
  ['signature', 'Signature', 200, 48],
];
const kindName = Object.fromEntries(kinds.map((k) => [k[0], k[1]])) as Record<FieldKind, string>;
const reckons: [Reckon, string][] = [
  ['sum', 'Sum'],
  ['product', 'Product'],
  ['average', 'Average'],
  ['least', 'Smallest'],
  ['greatest', 'Largest'],
];
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  session = shallowRef<Session | null>(null),
  items = ref<Item[]>([]),
  gone = ref<string[]>([]),
  page = ref(0),
  at = ref(-1),
  kind = ref<FieldKind>('text'),
  busy = ref(false),
  desk = useTemplateRef<HTMLElement>('desk'),
  room = ref(600);
let keys = 0;
const { job, starting, run, again } = useJob(props.id);
const file = computed(() => files.value.find((f) => f.handle && !f.error));
const sheets = computed(() => (session.value?.info.type === 'pdf' ? session.value.info.pages : [])),
  sheet = computed(() => sheets.value[page.value]),
  zoom = computed(() => (sheet.value ? Math.min(1.4, Math.max(0.4, (room.value - 12) / sheet.value.width)) : 1)),
  here = computed(() => items.value.filter((i) => i.page === page.value)),
  now = computed(() => items.value.find((i) => i.key === at.value));
const sizes = new ResizeObserver((e) => (room.value = e[0]?.contentRect.width || room.value));
watch(desk, (d) => {
  sizes.disconnect();
  if (d) sizes.observe(d);
});
function close() {
  if (session.value) {
    forget(session.value.session);
    void call('close', { session: session.value.session }).catch(() => undefined);
  }
  session.value = null;
  items.value = [];
  gone.value = [];
  at.value = -1;
  page.value = 0;
}
onUnmounted(() => {
  sizes.disconnect();
  turn++;
  close();
});
let turn = 0;
watch(
  file,
  async (f) => {
    const mine = ++turn;
    again();
    close();
    if (!f) return;
    busy.value = true;
    try {
      const s = await call('open', { handle: f.handle });
      if (mine !== turn) return void call('close', { session: s.session });
      session.value = s;
      const seen = new Set<string>();
      for (let p = 0; p < sheets.value.length; p++) {
        const c = await call('page', { session: s.session, page: p });
        if (mine !== turn) return;
        for (const w of c.fields) {
          // A group of buttons is one field, shown at its first place.
          if (seen.has(w.name)) continue;
          seen.add(w.name);
          items.value.push({
            key: keys++,
            was: w,
            page: p,
            area: w.area,
            kind: w.typeName === 'date' ? 'date' : (w.kind ?? (w.typeName as FieldKind)),
            name: w.name,
            options: w.options,
            required: w.required,
            tooltip: w.label === w.name ? '' : w.label,
            rule: { ...w.rule },
          });
        }
      }
    } catch (e) {
      if (mine === turn) report(e);
    } finally {
      if (mine === turn) busy.value = false;
    }
  },
  { immediate: true },
);
const free = (base: string) => {
  let n = base;
  for (let i = 2; items.value.some((x) => x.name === n); i++) n = `${base}-${i}`;
  return n;
};
function put(f: NewField): Item {
  const i: Item = {
    key: keys++,
    was: null,
    page: f.page,
    area: f.area,
    kind: f.kind,
    name: free(f.name),
    options: f.options?.length ? f.options : ['radio', 'dropdown', 'list'].includes(f.kind) ? ['First', 'Second'] : [],
    required: f.required ?? false,
    tooltip: f.tooltip ?? '',
    rule: { ...(f.kind === 'date' ? { date: 'yyyy-mm-dd' } : {}), ...f.rule },
  };
  items.value.push(i);
  return i;
}
function add() {
  const s = sheet.value,
    [, , w, h] = kinds.find((k) => k[0] === kind.value)!;
  if (!s) return;
  // Each new one lands a little lower, so none hides the last.
  const n = here.value.filter((i) => !i.was).length,
    y = Math.min(s.height - h, 40 + ((n * 34) % Math.max(1, s.height - 120)));
  at.value = put({ page: page.value, area: { x: 48, y, w, h }, kind: kind.value, name: kind.value }).key;
}
async function suggest() {
  if (!session.value) return;
  busy.value = true;
  try {
    const found = await call('suggestFields', { session: session.value.session, page: page.value });
    const over = (a: Area, b: Area) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    const fresh = found.filter((f) => !here.value.some((i) => over(i.area, f.area)));
    fresh.forEach(put);
    notify(
      fresh.length ? `${plural(fresh.length, 'field')} suggested` : 'No places to fill in were found on this page',
      fresh.length ? 'Check their names and places, and remove what you don’t need.' : 'You can add fields yourself.',
    );
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
function remove(i: Item) {
  if (i.was) gone.value.push(i.was.name);
  items.value = items.value.filter((x) => x !== i);
  if (at.value === i.key) at.value = -1;
}
function move(i: Item, by: number) {
  const list = items.value,
    a = list.indexOf(i),
    b = a + by;
  if (b < 0 || b >= list.length) return;
  [list[a], list[b]] = [list[b]!, list[a]!];
}
function choose(i: Item) {
  at.value = i.key;
  page.value = i.page;
}
const isText = computed(() => now.value && ['text', 'multiline'].includes(now.value.kind));
const isChoice = computed(() => now.value && ['radio', 'dropdown', 'list'].includes(now.value.kind));
const numeric = computed({
  get: () => now.value?.rule.decimals !== undefined && now.value.rule.decimals !== null,
  set: (on) => {
    if (!now.value) return;
    const { longest } = now.value.rule;
    now.value.rule = on ? { longest, decimals: 2 } : { longest };
  },
});
const others = computed(() => items.value.filter((i) => i.key !== at.value && i.kind === 'text'));
function setReckon(v: string) {
  const r = now.value?.rule;
  if (!r) return;
  r.reckon = (v || undefined) as Reckon | undefined;
  r.from = v ? (r.from ?? []) : [];
}
const lines = computed({
  get: () => now.value?.options.join('\n') ?? '',
  set: (v) => {
    if (now.value) now.value.options = v.split('\n');
  },
});
const tidy = (r: FieldRule): FieldRule =>
  Object.fromEntries(
    Object.entries(r).filter(([, v]) => v !== null && v !== undefined && v !== '' && !(Array.isArray(v) && !v.length)),
  );
const same = (a: FieldRule, b: FieldRule) => {
  const flat = (r: FieldRule) => JSON.stringify(Object.entries(tidy(r)).sort());
  return flat(a) === flat(b);
};
function steps(): Operation[] {
  const out: Operation[] = gone.value.map((name) => ({ op: 'delete-field', name }));
  const later: Operation[] = [];
  const names = new Map(items.value.flatMap((i) => (i.was && i.was.name !== i.name ? [[i.was.name, i.name] as const] : [])));
  const added: NewField[] = [];
  for (const i of items.value) {
    if (!i.was) {
      const { page: p, area, kind: k, required } = i;
      added.push({
        page: p,
        area,
        kind: k,
        name: i.name.trim(),
        options: i.options.map((o) => o.trim()).filter(Boolean),
        required,
        tooltip: i.tooltip.trim(),
        rule: tidy(i.rule),
      });
      continue;
    }
    const w = i.was,
      tip = w.label === w.name ? '' : w.label;
    if (i.name !== w.name || i.tooltip !== tip || i.required !== w.required)
      out.push({
        op: 'change-field',
        name: w.name,
        rename: i.name !== w.name ? i.name.trim() : undefined,
        tooltip: i.tooltip !== tip ? i.tooltip : undefined,
        required: i.required !== w.required ? i.required : undefined,
      });
    // Calculations follow a new name by themselves, so only a real change is written.
    const old = { ...w.rule, from: w.rule?.from?.map((f) => names.get(f) ?? f) };
    if (!same(i.rule, old)) later.push({ op: 'change-field', name: i.name.trim(), rule: tidy(i.rule) });
  }
  if (added.length) out.push({ op: 'add-fields', fields: added });
  out.push(...later);
  if (items.value.length > 1) out.push({ op: 'order-fields', names: items.value.map((i) => i.name.trim()) });
  return out;
}
function rename(to: string) {
  const i = now.value;
  if (!i) return;
  for (const x of items.value) if (x.rule.from) x.rule.from = x.rule.from.map((f) => (f === i.name ? to : f));
  i.name = to;
}
const problem = computed(() => {
  const names = items.value.map((i) => i.name.trim());
  if (names.some((n) => !n)) return 'Every field needs a name';
  const twice = names.find((n, i) => names.indexOf(n) !== i);
  return twice ? `Two fields are called ${twice}` : '';
});
function save() {
  if (file.value && !problem.value) void run([file.value], steps(), '{stem}-form.pdf');
}
</script>
<template>
  <ToolShell title="Build a form" summary="Suggest, place and order fields, and add sums and checks">
    <FileList v-if="!session" v-model="files" :kinds="['pdf']" />
    <p v-if="busy && !session" class="muted" role="status">Reading the document…</p>
    <template v-if="session && sheet">
      <div class="row bar">
        <button type="button" class="icon-btn" aria-label="Previous page" :disabled="page === 0" @click="page--">
          <AppIcon name="left" :size="18" /></button
        ><span class="num">Page {{ page + 1 }} of {{ sheets.length }}</span
        ><button type="button" class="icon-btn" aria-label="Next page" :disabled="page + 1 >= sheets.length" @click="page++">
          <AppIcon name="chevron" :size="18" /></button
        ><span class="grow" /><button type="button" class="link" @click="files = []">Use another file</button>
      </div>
      <div ref="desk" class="desk scroll">
        <TileSurface
          :key="page"
          :session="session.session"
          :version="session.version"
          :page="page"
          :width="sheet.width"
          :height="sheet.height"
          :zoom="zoom"
          :root="desk"
          :label="`Page ${page + 1}`"
          ><AreaBox
            v-for="i in here"
            :key="i.key"
            class="field-box"
            :area="i.area"
            :zoom="zoom"
            :max-w="sheet.width"
            :max-h="sheet.height"
            :min="8"
            :selected="i.key === at"
            :fixed="!!i.was || i.key !== at"
            :label="`Field ${i.name}`"
            @pick="at = i.key"
            @change="(a) => !i.was && (i.area = a)"
            ><span class="tag">{{ i.name }}</span></AreaBox
          ></TileSurface
        >
      </div>
    </template>
    <template #side>
      <ResultPanel v-if="job" :job="job" @again="again" />
      <form v-else class="stack form" @submit.prevent="save">
        <button type="button" class="btn wide" :disabled="!session || busy" @click="suggest">
          <AppIcon name="search" :size="18" />{{ busy ? 'Working…' : 'Suggest fields on this page' }}
        </button>
        <div class="row">
          <select v-model="kind" class="select grow" aria-label="Kind of field">
            <option v-for="k in kinds" :key="k[0]" :value="k[0]">{{ k[1] }}</option></select
          ><button type="button" class="btn" :disabled="!session" @click="add">Add field</button>
        </div>
        <template v-if="items.length">
          <h2>Order of the Tab key</h2>
          <ol class="order scroll">
            <li v-for="(i, n) in items" :key="i.key" :class="{ on: i.key === at }">
              <button type="button" class="grow name" :aria-pressed="i.key === at" @click="choose(i)">
                <span class="clip">{{ i.name || 'No name' }}</span><span class="hint"
                  >{{ kindName[i.kind] ?? 'Button' }}, page {{ i.page + 1 }}</span
                ></button
              ><button type="button" class="icon-btn" :aria-label="`Move ${i.name} up`" :disabled="!n" @click="move(i, -1)">
                <AppIcon name="up" :size="15" /></button
              ><button
                type="button"
                class="icon-btn"
                :aria-label="`Move ${i.name} down`"
                :disabled="n === items.length - 1"
                @click="move(i, 1)"
              >
                <AppIcon name="down" :size="15" /></button
              ><button type="button" class="icon-btn" :aria-label="`Remove ${i.name}`" @click="remove(i)">
                <AppIcon name="close" :size="15" />
              </button>
            </li>
          </ol>
        </template>
        <fieldset v-if="now" class="stack one">
          <legend class="label">{{ kindName[now.kind] ?? 'Field' }}</legend>
          <label class="field"
            ><span class="label">Name</span
            ><input :value="now.name" class="input" @input="rename(($event.target as HTMLInputElement).value)"
          /></label>
          <label class="field"
            ><span class="label">Help text</span
            ><input v-model="now.tooltip" class="input" placeholder="Read aloud by screen readers"
          /></label>
          <label v-if="isChoice && !now.was" class="field"
            ><span class="label">Choices, one on each line</span><textarea v-model="lines" class="input" rows="3" />
          </label>
          <ToggleSwitch v-model="now.required" label="Required" />
          <label v-if="now.kind === 'date'" class="field"
            ><span class="label">Written as</span
            ><select v-model="now.rule.date" class="select">
              <option
                v-for="d in new Set([now.rule.date, 'yyyy-mm-dd', 'dd/mm/yyyy', 'mm/dd/yyyy', 'dd.mm.yyyy', 'd mmmm yyyy'])"
                :key="d ?? ''"
              >
                {{ d }}
              </option>
            </select></label
          >
          <div v-if="now.was?.script" class="note">
            <AppIcon name="info" :size="18" />This field has its own script. It is never run and stays as it is.
          </div>
          <template v-else-if="isText">
            <label class="field"
              ><span class="label">Most characters</span
              ><NumberInput
                :model-value="now.rule.longest ?? null"
                :min="1"
                label="Most characters"
                @update:model-value="now.rule.longest = $event ?? undefined"
            /></label>
            <ToggleSwitch v-if="now.kind === 'text'" v-model="numeric" label="Numbers only" />
            <template v-if="numeric">
              <label class="field"
                ><span class="label">Digits after the point</span
                ><NumberInput
                  :model-value="now.rule.decimals ?? null"
                  :min="0"
                  :max="10"
                  label="Digits after the point"
                  @update:model-value="now.rule.decimals = $event ?? 0"
              /></label>
              <div class="row">
                <label class="field grow"
                  ><span class="label">Smallest</span
                  ><NumberInput
                    :model-value="now.rule.least ?? null"
                    label="Smallest"
                    @update:model-value="now.rule.least = $event ?? undefined" /></label
                ><label class="field grow"
                  ><span class="label">Largest</span
                  ><NumberInput
                    :model-value="now.rule.most ?? null"
                    label="Largest"
                    @update:model-value="now.rule.most = $event ?? undefined"
                /></label>
              </div>
              <label class="field"
                ><span class="label">Calculate</span
                ><select
                  class="select"
                  aria-label="Calculate"
                  :value="now.rule.reckon ?? ''"
                  @change="setReckon(($event.target as HTMLSelectElement).value)"
                >
                  <option value="">No, it is typed</option>
                  <option v-for="r in reckons" :key="r[0]" :value="r[0]">{{ r[1] }}</option>
                </select></label
              >
              <div v-if="now.rule.reckon" class="stack from" role="group" aria-label="Calculate from">
                <label v-for="o in others" :key="o.key" class="row"
                  ><input v-model="now.rule.from" type="checkbox" :value="o.name" />{{ o.name }}</label
                >
                <p v-if="!others.length" class="hint">Add the fields with the numbers first.</p>
              </div>
            </template>
          </template>
        </fieldset>
        <p v-if="problem" class="bad" role="alert">{{ problem }}</p>
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="!session || starting || !!problem || !(items.length || gone.length)"
        >
          Make the form
        </button>
        <p class="hint centre">{{ file ? 'Your original stays unchanged.' : 'Add a file to begin' }}</p>
      </form>
    </template>
  </ToolShell>
</template>
<style scoped>
.bar {
  align-items: center;
  font-size: 13.5px;
}
.desk {
  flex: 1;
  min-height: 0;
  background: var(--stage);
  border-radius: var(--r);
  padding: 6px;
}
.field-box {
  background: rgb(17 100 73 / 0.14);
}
.tag {
  position: absolute;
  left: 0;
  bottom: 100%;
  max-width: 180px;
  padding: 0 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  line-height: 15px;
  background: #116449;
  color: #fff;
  pointer-events: none;
}
.form {
  gap: 16px;
}
.order {
  display: grid;
  gap: 2px;
  max-height: 230px;
  margin: 0 -6px;
}
.order li {
  display: flex;
  align-items: center;
  border-radius: var(--r);
  padding: 2px 4px;
}
.order li:hover {
  background: var(--sunken);
}
.order .on {
  background: var(--tint);
  color: var(--tint-ink);
}
.order .icon-btn {
  width: 24px;
  height: 28px;
}
.name {
  display: grid;
  text-align: left;
  min-width: 0;
  font-size: 13.5px;
  padding: 3px 4px;
}
.one {
  gap: 12px;
  border: 0;
  padding: 14px 0 0;
  border-top: 1px solid var(--line);
}
.one legend {
  float: left;
}
.one legend + * {
  clear: both;
}
.from {
  gap: 6px;
  font-size: 13.5px;
}
.centre {
  text-align: center;
}
</style>
