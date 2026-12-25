<script setup lang="ts">
// How well mail apps show the HTML of an email. The answers come from a table inside the application.
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import {
  MAIL_APPS,
  MAIL_FAMILIES,
  SUPPORT_SOURCE,
  percent,
  supportReport,
  type Found,
  type MailPlatform,
} from '@/lib/mailSupport';

const props = defineProps<{ found: Found }>();
const emit = defineEmits<{ line: [line: number] }>();

const PLATFORMS: { id: MailPlatform; label: string; apps: number }[] = [
  { id: 'desktop' as const, label: 'Desktop' },
  { id: 'mobile' as const, label: 'Mobile' },
  { id: 'web' as const, label: 'Web' },
].map((p) => ({ ...p, apps: MAIL_APPS.filter((a) => a.platform === p.id).length }));

const platforms = ref<MailPlatform[]>(PLATFORMS.map((p) => p.id));
const families = ref<string[]>([...MAIL_FAMILIES]);
const about = ref(false);
const opened = ref<string[]>([]);

const report = computed(() => supportReport(props.found, families.value, platforms.value));
const parts = computed(() => {
  const s = report.value.shares;
  if (!s) return [];
  return [
    { id: 'no', label: 'Not shown', share: s.no, from: 0 },
    { id: 'partly', label: 'Partly shown', share: s.partly, from: s.no },
    { id: 'yes', label: 'Shown', share: s.yes, from: s.no + s.partly },
  ];
});
function toggle(slug: string) {
  opened.value = opened.value.includes(slug) ? opened.value.filter((s) => s !== slug) : [...opened.value, slug];
}
</script>

<template>
  <div class="support">
    <div class="support-top">
      <figure class="ring">
        <svg
          viewBox="0 0 120 120"
          role="img"
          :aria-label="report.shares ? `${percent(report.shares.yes)} shown by the chosen mail apps` : 'Nothing to count'"
        >
          <circle class="track" cx="60" cy="60" r="50" />
          <circle
            v-for="p in parts.filter((x) => x.share > 0)"
            :key="p.id"
            :class="p.id"
            cx="60"
            cy="60"
            r="50"
            pathLength="100"
            :stroke-dasharray="`${p.share * 100} 100`"
            :stroke-dashoffset="-p.from * 100"
          />
        </svg>
        <figcaption>
          <strong>{{ report.shares ? percent(report.shares.yes) : '–' }}</strong>
          <span>Mail app support</span>
        </figcaption>
      </figure>
      <div class="choices">
        <div class="row wrap platforms" role="group" aria-label="Kinds of mail app">
          <label v-for="p in PLATFORMS" :key="p.id" class="check-row" :title="`${p.apps} mail apps`">
            <input v-model="platforms" type="checkbox" :value="p.id" /><span>{{ p.label }}</span
            ><span class="hint">({{ p.apps }})</span>
          </label>
        </div>
        <div class="families" role="group" aria-label="Mail apps">
          <label v-for="f in report.families" :key="f.name" class="check-row">
            <input v-model="families" type="checkbox" :value="f.name" /><span class="family">{{ f.name }}</span>
            <span class="bar" aria-hidden="true"><span :style="{ width: `${(f.share ?? 0) * 100}%` }" /></span>
            <strong>{{ f.share === null ? '–' : percent(f.share) }}</strong>
          </label>
        </div>
        <div class="row wrap legend">
          <span v-for="p in [...parts].reverse()" :key="p.id" class="key"
            ><i :class="p.id" aria-hidden="true" />{{ p.label }} {{ Math.round(p.share * 100) }}%</span
          >
          <button type="button" class="link" :aria-expanded="about" @click="about = !about">How this is counted</button>
        </div>
      </div>
    </div>
    <p v-if="about" class="note">
      Each feature in this email is looked up for {{ MAIL_APPS.length }} mail apps. The ring shows how often the answer is yes.
      Every app counts the same, however many people use it. The answers come from {{ SUPPORT_SOURCE.name }}, updated
      {{ SUPPORT_SOURCE.updated }}, and are kept inside QuireHut. They are a guide, not a test in the real apps.
    </p>

    <p v-if="!report.shares" class="note">
      {{
        platforms.length && families.length ? 'This email has no HTML to check.' : 'Choose at least one mail app and one kind.'
      }}
    </p>
    <p v-else-if="!report.issues.length" class="note">The chosen mail apps show everything this email uses.</p>

    <article v-for="i in report.issues" :key="i.slug" class="issue" data-testid="mail-support-issue">
      <h4>{{ i.title }}</h4>
      <div class="issue-row">
        <span class="issue-label">Mail apps</span>
        <ul class="apps">
          <li v-for="a in i.apps" :key="a.name" :title="a.state === 'no' ? 'Not shown' : 'Partly shown'">
            <i :class="a.state" aria-hidden="true" /><span>{{ a.name }}</span>
            <span class="sr">{{ a.state === 'no' ? 'not shown' : 'partly shown' }}</span>
            <span v-for="n in a.notes" :key="n" class="mark">{{ n }}</span>
          </li>
        </ul>
      </div>
      <div class="issue-row">
        <span class="issue-label">On lines</span>
        <span class="row wrap lines">
          <button
            v-for="n in i.lines"
            :key="n"
            type="button"
            class="link"
            :aria-label="`Show line ${n} in the source`"
            @click="emit('line', n)"
          >
            {{ n }}
          </button>
        </span>
      </div>
      <div v-if="opened.includes(i.slug)" class="more">
        <p v-if="i.about">{{ i.about }}</p>
        <ol v-if="i.notes.length">
          <li v-for="[n, text] in i.notes" :key="n">
            <span class="mark">{{ n }}</span><span>{{ text }}</span>
          </li>
        </ol>
        <p class="hint">Last tried in these apps: {{ i.tested }}</p>
      </div>
      <button type="button" class="link more-button" :aria-expanded="opened.includes(i.slug)" @click="toggle(i.slug)">
        {{ opened.includes(i.slug) ? 'Show less' : 'Show more' }}
        <AppIcon name="chevron-down" :size="14" :class="{ turned: opened.includes(i.slug) }" />
      </button>
    </article>
  </div>
</template>

<style scoped>
.support {
  display: grid;
  gap: 14px;
}
.support-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 20px 36px;
  padding: 6px 4px 10px;
}
.ring {
  position: relative;
  flex: none;
  width: 184px;
  margin: 0;
}
.ring svg {
  display: block;
  transform: rotate(-90deg);
}
.ring circle {
  fill: none;
  stroke-width: 11;
}
.ring .track {
  stroke: var(--sunken);
}
.ring .yes {
  stroke: var(--action);
}
.ring .partly {
  stroke: var(--qh-amber);
}
.ring .no {
  stroke: var(--danger);
}
.ring figcaption {
  position: absolute;
  inset: 0;
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 2px;
}
.ring strong {
  color: var(--action);
  font-family: var(--display);
  font-size: 36px;
  font-weight: 600;
  line-height: 1.1;
  letter-spacing: -0.02em;
}
.ring span {
  color: var(--muted);
  font-size: 12px;
}
.choices {
  display: grid;
  flex: 1 1 260px;
  gap: 12px;
  min-width: 0;
  max-width: 420px;
}
.platforms {
  gap: 6px 18px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--line);
}
.families {
  display: grid;
  gap: 9px;
}
.check-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}
.check-row input {
  width: 16px;
  height: 16px;
  margin: 0;
  accent-color: var(--action);
}
.family {
  flex: 0 0 92px;
}
.check-row strong {
  flex: 0 0 40px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  text-align: right;
}
.bar {
  flex: 1;
  height: 6px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--sunken);
}
.bar > span {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--action);
}
.legend .link {
  white-space: nowrap;
}
.legend {
  gap: 6px 14px;
  color: var(--muted);
  font-size: 12px;
}
.key {
  display: inline-flex;
  white-space: nowrap;
  align-items: center;
  gap: 6px;
}
i {
  flex: none;
  width: 9px;
  height: 9px;
  border-radius: 3px;
  background: var(--action);
}
/* A round mark and a square one differ without their colours too. */
i.partly {
  border-radius: 50%;
  background: var(--qh-amber);
}
i.no {
  background: var(--danger);
}
.issue {
  display: grid;
  gap: 10px;
  padding: 16px 18px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--raised);
}
.issue h4 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.issue-row {
  display: grid;
  grid-template-columns: 78px minmax(0, 1fr);
  gap: 10px;
  font-size: 13px;
  line-height: 20px;
}
.issue-label {
  color: var(--muted);
}
.apps {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 16px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.apps li {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.mark {
  min-width: 18px;
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 5px;
  color: var(--muted);
  font-size: 11px;
  line-height: 16px;
  text-align: center;
}
.lines {
  gap: 4px 12px;
}
.more {
  display: grid;
  gap: 8px;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--sunken);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.more p {
  margin: 0;
}
.more ol {
  display: grid;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.more li {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}
.more-button {
  display: inline-flex;
  align-items: center;
  justify-self: start;
  gap: 4px;
  font-size: 13px;
}
.turned {
  transform: rotate(180deg);
}
</style>
