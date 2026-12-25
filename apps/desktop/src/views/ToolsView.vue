<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { familyOf } from '@/lib/navigate';
import { chooseAnother, currentOffer, openSearched, openTool, saveSettings, settings, togglePin } from '@/lib/store';
import { catalogue } from '@/lib/search';
import { groups } from '@/lib/tools';
const query = ref('');
const families = ['All', 'PDF', 'Image', 'Media', 'Markdown', 'Data', 'Files', 'Capture', 'Developer', 'Batch'] as const;
const family = ref<(typeof families)[number]>('All');
const matches = computed(() => catalogue(query.value));
const found = computed(() => matches.value.tools);
const visible = computed(() => {
  if (query.value.trim() || family.value === 'All') return found.value;
  return found.value.filter((t) => familyOf(t.id, t.group) === family.value);
});
const sections = computed(() => {
  if (query.value.trim())
    return [
      {
        name: visible.value.length ? (matches.value.closest ? 'Closest tools' : 'Best matches') : 'Nothing found',
        list: visible.value,
      },
    ];
  const grouped = groups.map((name) => ({ name, list: visible.value.filter((t) => t.group === name) }));
  return family.value === 'All' ? grouped : grouped.filter((s) => s.list.length);
});
function toggleFavourite(id: string) {
  const favourites = settings.favourites.includes(id)
    ? settings.favourites.filter((x) => x !== id)
    : [...settings.favourites, id];
  void saveSettings({ favourites });
}
function openFound(id: string) {
  if (query.value.trim()) openSearched(query.value, id || undefined);
  else if (id) openTool(id);
}
</script>
<template>
  <div class="tools scroll">
    <header>
      <div>
        <h1>All tools</h1>
        <p class="muted">Work offline. Review changes before replacing or moving files.</p>
      </div>
      <label class="search"
        ><AppIcon name="search" :size="19" /><input
          v-model="query"
          class="input"
          type="search"
          placeholder="Search by what you want to do"
          aria-label="Search tools"
          @keydown.enter="
            if (!$event.isComposing) {
              $event.preventDefault();
              openFound((query.trim() ? found[0]?.id : visible[0]?.id) ?? '');
            }
          "
      /></label>
    </header>
    <section v-if="currentOffer" class="row">
      <p class="grow clip">Use current file {{ currentOffer.name }}</p>
      <button type="button" class="btn" @click="chooseAnother()">Choose another</button>
    </section>
    <p v-if="query.trim() && family !== 'All'" role="status">Searching all categories</p>
    <div class="filters" role="group" aria-label="Filter tools">
      <button v-for="name in families" :key="name" type="button" :aria-pressed="family === name" @click="family = name">
        {{ name }}
      </button>
    </div>
    <section v-for="s in sections" :key="s.name">
      <h2>
        {{ s.name }}<span v-if="s.list.length" class="badge num">{{ s.list.length }}</span>
      </h2>
      <p v-if="!s.list.length" class="muted">Try a simpler word, such as “shrink”, “join” or “scan”.</p>
      <ul v-else class="cards">
        <li v-for="t in s.list" :key="t.id" class="tool-item">
          <button type="button" class="card" @click="openFound(t.id)">
            <span class="ic"><AppIcon :name="t.icon" :size="22" /></span
            ><span class="grow"
              ><strong>{{ t.name }}</strong
              ><span>{{ t.summary }}</span></span
            >
          </button>
          <button
            type="button"
            class="pin"
            :aria-pressed="settings.pins.includes(t.id)"
            :aria-label="`${settings.pins.includes(t.id) ? 'Unpin' : 'Pin'} ${t.name} ${settings.pins.includes(t.id) ? 'from' : 'to'} sidebar`"
            :title="settings.pins.includes(t.id) ? 'Unpin from sidebar' : 'Pin to sidebar'"
            @click="togglePin(t.id)"
          >
            <AppIcon name="pin" :size="16" />
          </button>
          <button
            type="button"
            class="star"
            :aria-pressed="settings.favourites.includes(t.id)"
            :aria-label="`${t.name} is a favourite`"
            :title="settings.favourites.includes(t.id) ? 'Remove from Home favourites' : 'Show on Home as a favourite'"
            @click="toggleFavourite(t.id)"
          >
            <AppIcon name="star" :size="16" />
          </button>
        </li>
      </ul>
    </section>
  </div>
</template>
<style scoped>
.tools {
  height: 100%;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
  display: grid;
  gap: clamp(22px, 2.4vw, 30px);
  align-content: start;
}
.tools > * {
  max-width: 1320px;
  width: 100%;
  margin: 0 auto;
}
header {
  display: flex;
  align-items: end;
  gap: 20px;
  justify-content: space-between;
  flex-wrap: wrap;
}
header p {
  margin-top: 4px;
  font-size: 13px;
}
.search {
  position: relative;
  width: min(440px, 100%);
}
.search svg {
  position: absolute;
  left: 13px;
  top: 12px;
  color: var(--faint);
}
.search .input {
  min-height: 42px;
  padding-left: 40px;
  border-radius: 12px;
}
.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.filters button {
  min-height: 32px;
  padding: 0 12px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--muted);
  font-size: 13px;
}
.filters button:hover {
  border-color: color-mix(in srgb, var(--action) 35%, var(--line));
  color: var(--ink);
}
.filters button[aria-pressed='true'] {
  background: var(--tint);
  border-color: color-mix(in srgb, var(--action) 45%, var(--line));
  color: var(--tint-ink);
}
section {
  display: grid;
  gap: 10px;
}
h2 {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 15px;
  color: var(--muted);
}
h2 .badge {
  font-size: 11px;
}
.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 230px), 1fr));
  gap: 14px 12px;
}
.tool-item {
  position: relative;
  display: flex;
  min-width: 0;
}
.card {
  display: flex;
  gap: 12px;
  align-items: center;
  width: 100%;
  height: 100%;
  /* The same above and below, and enough for the pin and the star on the corner to stay clear of the name. */
  padding: 20px 14px;
  text-align: left;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  transition:
    border-color var(--fast),
    box-shadow var(--slow),
    translate var(--slow) var(--ease);
}
.star {
  position: absolute;
  top: -7px;
  right: -7px;
  z-index: 2;
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--panel);
  box-shadow: var(--shadow-1);
  color: var(--faint);
  transition:
    background var(--fast),
    border-color var(--fast),
    color var(--fast);
}
.star:hover {
  border-color: color-mix(in srgb, var(--action) 35%, var(--line));
  color: var(--ink);
}
.star[aria-pressed='true'] {
  border-color: color-mix(in srgb, var(--warn) 35%, var(--line));
  background: var(--warn-tint);
  color: var(--warn);
}
.star[aria-pressed='true'] svg {
  fill: currentColor;
}
.pin {
  position: absolute;
  top: -7px;
  right: 25px;
  z-index: 2;
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--panel);
  box-shadow: var(--shadow-1);
  color: var(--faint);
  transition:
    background var(--fast),
    border-color var(--fast),
    color var(--fast);
}
.pin:hover {
  border-color: color-mix(in srgb, var(--action) 35%, var(--line));
  color: var(--ink);
}
.pin[aria-pressed='true'] {
  border-color: color-mix(in srgb, var(--action) 55%, var(--line));
  background: color-mix(in srgb, var(--action) 18%, var(--panel));
  color: var(--action);
}
.card:hover {
  border-color: color-mix(in srgb, var(--action) 45%, var(--line));
  box-shadow: var(--shadow-2);
  translate: 0 -1px;
}
.ic {
  display: grid;
  place-items: center;
  width: 42px;
  height: 42px;
  flex: none;
  border-radius: 11px;
  background: var(--tint);
  color: var(--action);
}
.grow {
  display: grid;
  gap: 2px;
  min-width: 0;
}
strong {
  font-size: 14px;
  font-weight: 600;
  line-height: 1.35;
}
.grow span {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.35;
}
@media (max-width: 1000px) {
  .tools {
    padding: 22px 18px 32px;
  }
}
</style>
