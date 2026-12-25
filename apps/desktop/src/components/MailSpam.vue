<script setup lang="ts">
// What the rules of SpamAssassin say about an email, without asking another computer.
import { computed, ref } from 'vue';
import { SPAM_LIMIT, advice, counts, points, spamLevel, type SpamReport } from '@/lib/spam';

const props = defineProps<{ report: SpamReport | null; state: 'busy' | 'ready' | 'failed' }>();
const emit = defineEmits<{ again: [] }>();

const PLACES = { header: 'Headers', text: 'Text', link: 'Links', several: 'Whole email' } as const;
const WORDS = {
  low: { title: 'Looks fine', text: 'These rules find little that looks like spam.' },
  near: { title: 'Could be better', text: 'Below the limit, but not by much. Look at the rules with the most points.' },
  spam: { title: 'Looks like spam', text: 'A filter with these rules would mark this email as spam.' },
} as const;

const about = ref(false);
const level = computed(() => spamLevel(props.report?.score ?? 0));
const shown = computed(() => Math.round((props.report?.score ?? 0) * 10) / 10);
const share = computed(() => Math.min(1, Math.max(0, (props.report?.score ?? 0) / SPAM_LIMIT)) * 100);
/** The gauge has a part for each point. */
const ARC = 'M 14 100 A 86 86 0 0 1 186 100';
const PARTS = Array.from({ length: SPAM_LIMIT - 1 }, (_, i) => {
  const angle = Math.PI * (1 - (i + 1) / SPAM_LIMIT);
  const at = (radius: number) => `${100 + radius * Math.cos(angle)} ${100 - radius * Math.sin(angle)}`;
  return `M ${at(74)} L ${at(98)}`;
});
const todo = computed(() =>
  [...new Set((props.report?.hits ?? []).filter((h) => h.score > 0).map((h) => advice(h.name)))].filter(Boolean),
);
</script>

<template>
  <div class="spam">
    <p v-if="state === 'busy'" class="note" role="status">Checking this email…</p>
    <div v-else-if="state === 'failed' || !report" class="note warn" role="alert">
      This email couldn’t be checked.
      <button type="button" class="link" @click="emit('again')">Try again</button>
    </div>
    <template v-else>
      <section class="spam-top" :class="level" aria-label="Spam score">
        <figure class="gauge">
          <svg viewBox="0 0 200 106" aria-hidden="true">
            <path class="track" :d="ARC" />
            <path v-if="share > 0" class="fill" :d="ARC" pathLength="100" :stroke-dasharray="`${share} 100`" />
            <path v-for="p in PARTS" :key="p" class="gap" :d="p" />
          </svg>
          <figcaption>
            <p class="score" data-testid="mail-spam-score">
              <strong>{{ shown }}</strong><span class="sr">of {{ SPAM_LIMIT }} points</span>
            </p>
            <div class="scale-text" aria-hidden="true">
              <span>0</span><span>score</span><span>{{ SPAM_LIMIT }}</span>
            </div>
          </figcaption>
        </figure>
        <div class="verdict">
          <h4>{{ WORDS[level].title }}</h4>
          <p>{{ WORDS[level].text }}</p>
          <p>Filters usually call an email spam from {{ SPAM_LIMIT }} points.</p>
        </div>
      </section>

      <section v-if="todo.length" class="todo" aria-label="What you can change">
        <h4>What you can change</h4>
        <ul>
          <li v-for="t in todo" :key="t">{{ t }}</li>
        </ul>
      </section>

      <section class="found" aria-label="Rules that matched">
        <h4>Rules that matched</h4>
        <p v-if="!report.hits.length" class="hint">No rule matched.</p>
        <table v-else data-testid="mail-spam-rules">
          <thead>
            <tr>
              <th scope="col" class="number">Points</th>
              <th scope="col">Rule name</th>
              <th scope="col">Description</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="h in report.hits" :key="h.name">
              <td class="number" :class="{ warn: counts(h) && h.score > 0, bad: h.score >= 1, good: counts(h) && h.score < 0 }">
                {{ points(h.score) }}
              </td>
              <td class="name selectable">{{ h.name }}</td>
              <td>
                <span class="where">{{ PLACES[h.where] }}:</span> {{ h.about || 'No description' }}
              </td>
            </tr>
          </tbody>
        </table>
        <div class="row wrap more">
          <button type="button" class="link" :aria-expanded="about" @click="about = !about">How this is counted</button>
        </div>
      </section>

      <p v-if="about" class="note">
        {{ report.checked }} rules of Apache SpamAssassin looked at this email on your computer. {{ report.skipped }} more had no
        answer, because they need the path of a delivered email. Mail filters usually call an email spam from
        {{ SPAM_LIMIT }} points. Negative points speak for the email.
      </p>
      <p class="hint">
        Not in the score: blacklists, SPF, DKIM, DMARC and the good name of the sender. They need the internet or a real delivery.
        Mail services use their own filters too, so a low score doesn’t promise the inbox.
      </p>
    </template>
  </div>
</template>

<style scoped>
.spam {
  display: grid;
  gap: 18px;
}
.spam h4 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}
.spam-top {
  --mark: var(--action);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 18px 32px;
  padding: 20px 22px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--raised);
}
.spam-top.near {
  --mark: var(--warn);
}
.spam-top.spam {
  --mark: var(--danger);
}
.gauge {
  position: relative;
  flex: none;
  width: 200px;
  margin: 0;
}
.gauge svg {
  display: block;
}
.gauge path {
  fill: none;
  stroke-width: 20;
}
.gauge .track {
  stroke: var(--sunken);
}
.gauge .fill {
  stroke: var(--mark);
}
.gauge .gap {
  stroke: var(--raised);
  stroke-width: 4;
}
.score {
  position: absolute;
  top: 48px;
  right: 0;
  left: 0;
  margin: 0;
  text-align: center;
}
.score strong {
  color: var(--mark);
  font-family: var(--display);
  font-size: 42px;
  font-weight: 600;
  line-height: 1.1;
  letter-spacing: -0.02em;
}
.scale-text {
  display: flex;
  justify-content: space-between;
  padding: 4px 9px 0;
  color: var(--muted);
  font-size: 12px;
}
.verdict {
  flex: 1 1 260px;
  min-width: 0;
}
.verdict p {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: 13px;
}
.todo {
  padding: 16px 20px;
  border-radius: var(--r-l);
  background: var(--tint);
  color: var(--tint-ink);
}
.todo ul {
  display: grid;
  gap: 5px;
  margin: 8px 0 0;
  padding-left: 18px;
  font-size: 13px;
}
.found {
  display: grid;
  gap: 10px;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
}
th {
  padding: 6px 10px;
  color: var(--muted);
  font-size: 12px;
  font-weight: 500;
  text-align: left;
}
td {
  padding: 10px;
  border-top: 1px solid var(--line);
  vertical-align: top;
  overflow-wrap: anywhere;
}
.number {
  width: 72px;
  font-variant-numeric: tabular-nums;
  text-align: right;
}
td.number {
  font-weight: 600;
}
td.warn {
  color: var(--warn);
}
td.bad {
  color: var(--danger);
}
td.good {
  color: var(--action);
}
.name {
  width: 38%;
  font-size: 12px;
}
.where {
  color: var(--muted);
}
.more {
  gap: 6px 18px;
  font-size: 13px;
}
</style>
