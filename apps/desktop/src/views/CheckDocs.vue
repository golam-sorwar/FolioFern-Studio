<script setup lang="ts">
/** Automatic observations about one PDF, grouped by what they matter for. */
import { computed, ref, watch } from 'vue';
import type { CheckArea } from '@/bindings/CheckArea';
import type { DocumentCheck } from '@/bindings/DocumentCheck';
import type { Finding } from '@/bindings/Finding';
import type { Level } from '@/bindings/Level';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SignatureInfo } from '@/bindings/SignatureInfo';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import { call } from '@/lib/bridge';
import { explainFinding } from '@/lib/findings';
import { plural } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { openTool, report } from '@/lib/store';
const props = defineProps<{ files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  result = ref<DocumentCheck | null>(null),
  busy = ref(false);
const file = computed(() => files.value.find((f) => f.handle && !f.error));
const areas: { id: CheckArea; name: string; icon: IconName; about: string }[] = [
  { id: 'reading', name: 'Reading', icon: 'book', about: 'For screen readers, search and reuse' },
  { id: 'printing', name: 'Printing', icon: 'print', about: 'For office printers and print shops' },
  { id: 'privacy', name: 'Privacy', icon: 'shield', about: 'What a recipient could learn' },
];
const icon: Record<Level, IconName> = { good: 'check', info: 'info', warning: 'warning', problem: 'warning' };
const list = (a: CheckArea) => result.value?.findings.filter((f) => f.area === a) ?? [];
const open = (a: CheckArea) => list(a).filter((f) => f.level === 'warning' || f.level === 'problem').length;
const where = (f: Finding) =>
  f.pages.length
    ? `${f.pages.length === 1 ? 'Page' : 'Pages'} ${f.pages
        .slice(0, 8)
        .map((p) => p + 1)
        .join(', ')}${f.pages.length > 8 ? ` and ${f.pages.length - 8} more` : ''}`
    : '';
function verdict(s: SignatureInfo): { title: string; tone: Level; text: string } {
  if (s.integrity === 'broken')
    return { title: 'Signature doesn’t match', tone: 'problem', text: 'The signed content was changed. Don’t rely on it.' };
  if (s.integrity === 'unsupported')
    return { title: 'Signature couldn’t be checked', tone: 'warning', text: 'It uses a method this app doesn’t support.' };
  return {
    title: s.laterChanges ? 'Signed part unchanged, with later additions' : 'Unchanged since signing',
    tone: s.laterChanges ? 'info' : 'good',
    text: s.laterChanges
      ? 'Something was added after this signature, such as another signature or a comment.'
      : 'The whole file is covered by this signature.',
  };
}
let turn = 0;
watch(
  file,
  async (f) => {
    const mine = ++turn;
    result.value = null;
    if (!f) return;
    busy.value = true;
    try {
      const r = await call('check', { handle: f.handle });
      if (mine === turn) result.value = r;
    } catch (e) {
      if (mine === turn) {
        report(e);
        files.value = [];
      }
    } finally {
      if (mine === turn) busy.value = false;
    }
  },
  { immediate: true },
);
</script>
<template>
  <div class="check scroll">
    <header>
      <h1>Check document</h1>
      <p class="muted">Finds likely problems before you share, print or archive a PDF.</p>
    </header>
    <FileList v-model="files" :kinds="['pdf']" title="Add a PDF" />
    <p v-if="busy" class="muted" role="status">Checking every page…</p>
    <template v-if="result">
      <section v-if="result.signatures.length" class="card stack">
        <h2>{{ plural(result.signatures.length, 'signature') }}</h2>
        <article v-for="(s, i) in result.signatures" :key="i" class="sign">
          <span class="mark" :class="verdict(s).tone"><AppIcon :name="icon[verdict(s).tone]" :size="18" /></span>
          <div class="grow">
            <strong>{{ verdict(s).title }}</strong>
            <p class="muted">{{ verdict(s).text }}</p>
            <dl>
              <dt>Certificate name</dt>
              <dd class="selectable">{{ s.signer || 'Unknown' }}</dd>
              <dt>Issued by</dt>
              <dd class="selectable">{{ s.selfSigned ? 'The signer’s own certificate' : s.issuer || 'Unknown' }}</dd>
              <template v-if="s.signedAt"
                ><dt>Stated time</dt>
                <dd class="num">{{ s.signedAt }}</dd></template
              ><template v-if="s.validUntil"
                ><dt>Valid until</dt>
                <dd class="num">{{ s.validUntil }}<span v-if="!s.inDate" class="bad">, not valid when signed</span></dd></template
              ><template v-if="s.reason"
                ><dt>Reason</dt>
                <dd class="selectable">{{ s.reason }}</dd></template
              >
            </dl>
          </div>
        </article>
        <p class="hint">
          This app confirms that the content matches the signature. It can’t confirm who owns the certificate, whether it was
          revoked, or whether it is trusted. Ask the signer if it matters.
        </p>
      </section>
      <div class="cols">
        <section v-for="a in areas" :key="a.id" class="card stack">
          <div class="head">
            <AppIcon :name="a.icon" />
            <div class="grow">
              <h2>{{ a.name }}</h2>
              <p class="hint">{{ a.about }}</p>
            </div>
            <span class="badge" :class="{ warn: open(a.id) }">{{ open(a.id) ? `${open(a.id)} to review` : 'Clear' }}</span>
          </div>
          <ul>
            <li v-for="f in list(a.id)" :key="f.code">
              <span class="mark small" :class="f.level"><AppIcon :name="icon[f.level]" :size="15" /></span>
              <div>
                <strong>{{ explainFinding(f).title }}</strong>
                <p v-if="explainFinding(f).text" class="muted">{{ explainFinding(f).text }}</p>
                <p v-if="where(f)" class="muted num">{{ where(f) }}</p>
                <button
                  v-if="explainFinding(f).tool"
                  type="button"
                  class="link"
                  @click="openTool(explainFinding(f).tool!, files)"
                >
                  {{ explainFinding(f).action }}
                </button>
              </div>
            </li>
          </ul>
        </section>
      </div>
      <p class="hint">Automatic checks can miss problems and don’t certify accessibility, print readiness or privacy.</p>
    </template>
  </div>
</template>
<style scoped>
.check {
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 28px 32px;
}
header {
  display: grid;
  gap: 4px;
}
.check > * {
  flex: none;
}
.check > :deep(.files.empty) {
  flex: 1;
}
.card {
  padding: 20px;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  gap: 14px;
  align-content: start;
}
.cols {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: 16px;
  align-items: start;
}
.head {
  display: flex;
  gap: 12px;
  align-items: flex-start;
}
.head > svg {
  color: var(--action);
  margin-top: 1px;
}
ul {
  display: grid;
  gap: 14px;
}
li,
.sign {
  display: flex;
  gap: 10px;
  font-size: 13.5px;
  line-height: 1.45;
}
li > div {
  min-width: 0;
  overflow-wrap: anywhere;
}
.sign {
  gap: 14px;
}
.sign + .sign {
  padding-top: 14px;
  border-top: 1px solid var(--line);
}
.mark {
  flex: none;
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 50%;
  background: var(--sunken);
  color: var(--muted);
}
.mark.small {
  width: 24px;
  height: 24px;
  margin-top: -2px;
}
.good {
  background: var(--tint);
  color: var(--tint-ink);
}
.warning {
  background: var(--warn-tint);
  color: var(--warn);
}
.problem {
  background: var(--danger-tint);
  color: var(--danger);
}
dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 4px 16px;
  margin-top: 8px;
  font-size: 13px;
}
dt {
  color: var(--muted);
}
dd {
  overflow-wrap: anywhere;
}
</style>
