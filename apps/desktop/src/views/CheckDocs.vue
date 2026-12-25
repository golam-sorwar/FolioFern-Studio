<script setup lang="ts">
/** Facts about one file at once, and observations about every page of a PDF when asked. */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import type { Addition } from '@/bindings/Addition';
import type { ChainTrust } from '@/bindings/ChainTrust';
import type { CheckArea } from '@/bindings/CheckArea';
import type { DocumentCheck } from '@/bindings/DocumentCheck';
import type { Finding } from '@/bindings/Finding';
import type { Level } from '@/bindings/Level';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Revocation } from '@/bindings/Revocation';
import type { SignatureInfo } from '@/bindings/SignatureInfo';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import { call } from '@/lib/bridge';
import { formatName } from '@/lib/describe';
import { explainFinding, pageGroups, pictureFindings } from '@/lib/findings';
import { bytes, exact, fromPt, plural } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { notify, openTool, report, settings } from '@/lib/store';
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
const additions: Record<Addition, string> = {
  evidence: 'data for checking signatures',
  'time-stamp': 'a time stamp',
  signature: 'another signature',
  answers: 'answers in form fields',
  comments: 'comments',
  content: 'other content',
};
const trust: Record<ChainTrust, string> = {
  unknown: 'Unknown. Certificates are missing',
  trusted: 'Yes, through a certificate you trust',
  'not-trusted': 'No. It leads to a certificate you haven’t chosen to trust',
  invalid: 'No. A certificate is expired, damaged or not allowed for this',
};
const revoked: Record<Revocation, string> = {
  unknown: 'Unknown. The file holds no revocation evidence for it',
  'not-listed': 'Not withdrawn in the evidence in this file',
  outdated: 'Unknown. The revocation evidence in this file is too old',
  revoked: 'Withdrawn by its issuer',
};
const rules = ['', 'No changes', 'Filling in and signing', 'Filling in, signing and comments'];
/** Certificates chosen on this computer. */
const trusted = ref<string[]>([]);
async function listTrusted() {
  try {
    trusted.value = await call('trusted');
  } catch (e) {
    report(e);
  }
}
onMounted(listTrusted);
async function changeTrusted(name?: string) {
  try {
    if (name) await call('removeTrusted', { name });
    else {
      const added = await call('addTrusted');
      if (!added) return;
      notify('Certificate added', added.join(', '));
    }
    await listTrusted();
    if (result.value) await look();
  } catch (e) {
    report(e);
  }
}
function verdict(s: SignatureInfo): { title: string; tone: Level; text: string } {
  if (s.integrity === 'broken')
    return { title: 'Signature doesn’t match', tone: 'problem', text: 'The signed content was changed. Don’t rely on it.' };
  if (s.integrity === 'unsupported')
    return { title: 'Signature couldn’t be checked', tone: 'warning', text: 'It uses a method this app doesn’t support.' };
  if (s.isStamp)
    return {
      title: s.laterChanges ? 'Time stamp holds, with later additions' : 'Time stamp holds',
      tone: s.laterChanges ? 'info' : 'good',
      text: 'It proves that this version existed at the stated time.',
    };
  if (s.allowed === false || s.additions?.includes('content'))
    return {
      title:
        s.allowed === false ? 'Changed in a way the author didn’t allow' : 'Signed part unchanged, but the document was changed',
      tone: 'warning',
      text: 'The signed version is still inside the file. What you see now is different from it.',
    };
  return {
    title: s.laterChanges ? 'Signed part unchanged, with later additions' : 'Unchanged since signing',
    tone: s.laterChanges ? 'info' : 'good',
    text: s.laterChanges
      ? s.additions
        ? `Added afterwards: ${s.additions.map((a) => additions[a]).join(', ') || 'only technical data'}.`
        : 'Something was added after this signature. It couldn’t be compared with the signed version.'
      : 'The whole file is covered by this signature.',
  };
}
/** Known from opening the file, without going through its pages. */
const facts = computed(() => {
  const f = file.value,
    i = f?.info;
  if (!f || !i) return [];
  const rows: [string, string][] = [];
  const add = (name: string, value: string | false | null | undefined) => {
    if (value) rows.push([name, value]);
  };
  if (i.type === 'pdf') {
    const p = i.pages[0],
      u = settings.units;
    add('Type', `PDF ${i.version}`);
    add('Pages', i.pages.length.toLocaleString());
    if (p) {
      const same = i.pages.every((x) => Math.abs(x.width - p.width) < 1 && Math.abs(x.height - p.height) < 1);
      add('Page size', `${fromPt(p.width, u)} × ${fromPt(p.height, u)} ${u}${same ? '' : ', others differ'}`);
    }
    add('Title', i.title);
    add('Author', i.author);
    add('Language', i.language);
    add(
      'Fonts',
      i.fonts.length > 0 && `${i.fonts.slice(0, 4).join(', ')}${i.fonts.length > 4 ? ` and ${i.fonts.length - 4} more` : ''}`,
    );
    add('Form', i.formFields > 0 && plural(i.formFields, 'field'));
    add(
      'Protected',
      i.encrypted && (i.mayEdit ? 'With a password' : 'With a password. Author restricted changes, but a copy can be edited'),
    );
    add('Signed', i.signed && 'Yes. Any change needs a new copy');
    add('Attached files', i.attachments.length > 0 && String(i.attachments.length));
  } else if (i.type === 'image') {
    add('Type', formatName[i.format] ?? i.format.toUpperCase());
    add('Dimensions', `${i.width.toLocaleString()} × ${i.height.toLocaleString()} px`);
    if (i.ppi) {
      const at = (px: number) => fromPt((px / i.ppi!) * 72, settings.units);
      add('Print size', `${at(i.width)} × ${at(i.height)} ${settings.units} at ${Math.round(i.ppi)} PPI`);
    }
    add('Colour', `${i.profile ?? 'No profile, usually shown as sRGB'}, ${i.bitDepth}-bit`);
    add('Transparency', i.alpha && 'Yes');
  }
  add('File size', `${bytes(f.bytes)} (${exact(f.bytes)})`);
  return rows;
});
const pictures = computed(() => (file.value?.info?.type === 'image' ? pictureFindings(file.value.info) : []));
const groups = computed(() => pageGroups(result.value?.pages ?? []));
const readable = computed(() => {
  const all = result.value?.pages ?? [];
  return all.length
    ? `${all.filter((p) => p.letters > 0).length} of ${plural(all.length, 'page')} have text that can be selected`
    : '';
});
const lowest = computed(() => {
  const all = (result.value?.pages ?? []).flatMap((p) => (p.dpi ? [p.dpi] : []));
  return all.length ? `, and the coarsest picture has ${Math.round(Math.min(...all))} DPI` : '';
});

let turn = 0;
function stop() {
  turn++;
  if (busy.value && looking) void call('cancelCheck', { handle: looking }).catch(() => undefined);
  busy.value = false;
}
let looking = '';
watch(file, () => {
  stop();
  result.value = null;
});
onUnmounted(stop);
async function look() {
  const f = file.value;
  if (!f) return;
  const mine = ++turn;
  busy.value = true;
  looking = f.handle;
  try {
    const r = await call('check', { handle: f.handle });
    if (mine === turn) result.value = r;
  } catch (e) {
    if (mine === turn) report(e);
  } finally {
    if (mine === turn) busy.value = false;
  }
}
</script>
<template>
  <div class="check scroll">
    <header>
      <h1>Check document</h1>
      <p class="muted">See what is in a PDF or picture, and find likely problems before you share, print or archive it.</p>
    </header>
    <FileList v-model="files" :kinds="['pdf', 'image']" title="Add a PDF or picture" />
    <section v-if="facts.length" class="card stack">
      <dl class="facts">
        <template v-for="[name, value] in facts" :key="name"
          ><dt>{{ name }}</dt>
          <dd class="selectable num">{{ value }}</dd></template
        >
      </dl>
      <div v-if="file?.info?.type === 'pdf' && !result" class="row">
        <template v-if="busy"
          ><div class="progress unknown wait" aria-hidden="true"><i /></div>
          <p class="muted grow" role="status">Looking through every page…</p>
          <button type="button" class="btn" @click="stop">Cancel</button></template
        ><template v-else
          ><button type="button" class="btn primary" @click="look">Check every page</button>
          <p class="hint grow">Text, scans, picture resolution, missing letters, signatures and hidden data.</p></template
        >
      </div>
      <ul v-if="pictures.length">
        <li v-for="p in pictures" :key="p.key">
          <span class="mark small" :class="p.serious ? 'warning' : 'info'"
            ><AppIcon :name="p.serious ? 'warning' : 'info'" :size="15"
          /></span>
          <div>
            <strong>{{ p.title }}</strong>
            <p v-if="p.text" class="muted">{{ p.text }}</p>
            <button v-if="p.tool" type="button" class="link" @click="openTool(p.tool, files, p.values)">{{ p.action }}</button>
          </div>
        </li>
      </ul>
    </section>
    <template v-if="result">
      <section v-if="groups.length" class="card stack">
        <div>
          <h2>Pages</h2>
          <p class="hint">{{ readable }}{{ lowest }}.</p>
        </div>
        <ul class="pages">
          <li v-for="g in groups" :key="g.key">
            <div>
              <strong>{{ g.title }}</strong>
              <p class="muted num">{{ g.pages.length > 90 ? `${g.pages.slice(0, 90)}…` : g.pages }}</p>
              <p v-if="g.text" class="muted">{{ g.text }}</p>
              <button v-if="g.tool" type="button" class="link" @click="openTool(g.tool, files, g.values)">{{ g.action }}</button>
            </div>
          </li>
        </ul>
      </section>
      <section v-if="result.signatures.length" class="card stack">
        <h2>{{ plural(result.signatures.length, 'signature') }}</h2>
        <article v-for="(s, i) in result.signatures" :key="i" class="sign">
          <span class="mark" :class="verdict(s).tone"><AppIcon :name="icon[verdict(s).tone]" :size="18" /></span>
          <div class="grow">
            <strong>{{ verdict(s).title }}</strong>
            <p class="muted">{{ verdict(s).text }}</p>
            <dl>
              <template v-if="s.versions > 1 && s.version"
                ><dt>Covers</dt>
                <dd class="num">Version {{ s.version }} of {{ s.versions }}</dd></template
              ><template v-if="s.certified"
                ><dt>Allowed afterwards</dt>
                <dd>
                  {{ rules[s.certified] }}<span v-if="s.allowed === null" class="muted">. Whether that was kept is unknown</span>
                </dd></template
              >
              <dt>{{ s.isStamp ? 'Time service' : 'Certificate name' }}</dt>
              <dd class="selectable">{{ s.signer || 'Unknown' }}</dd>
              <template v-if="!s.isStamp"
                ><dt>Issued by</dt>
                <dd class="selectable">{{ s.selfSigned ? 'The signer’s own certificate' : s.issuer || 'Unknown' }}</dd></template
              >
              <dt>Trusted by you</dt>
              <dd>{{ trust[s.trust] }}</dd>
              <template v-if="s.chain.length > 1"
                ><dt>Certificates</dt>
                <dd class="selectable">{{ s.chain.join(' → ') }}</dd></template
              ><template v-if="!s.isStamp && !s.selfSigned"
                ><dt>Withdrawn</dt>
                <dd :class="{ bad: s.revoked === 'revoked' }">{{ revoked[s.revoked] }}</dd></template
              ><template v-if="s.stamp && !s.isStamp"
                ><dt>Time stamp</dt>
                <dd class="num">
                  {{
                    s.stamp.integrity === 'intact'
                      ? `${s.stamp.time}, by ${s.stamp.authority}. Trusted by you: ${trust[s.stamp.trust]}`
                      : 'It doesn’t match, or couldn’t be checked'
                  }}
                </dd></template
              ><template v-if="s.signedAt"
                ><dt>{{ s.isStamp ? 'Time' : 'Stated time' }}</dt>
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
        <div class="stack trusted">
          <h3>Certificates you trust</h3>
          <ul v-if="trusted.length">
            <li v-for="t in trusted" :key="t">
              <span class="grow clip">{{ t }}</span><button
                type="button"
                class="link"
                :aria-label="`Remove ${t}`"
                @click="changeTrusted(t)"
              >
                Remove
              </button>
            </li>
          </ul>
          <button type="button" class="btn" @click="changeTrusted()">Add a certificate file…</button>
          <p class="hint">
            Nothing is looked up online. Revocation is read only from evidence already in the file. A time without a time stamp
            comes from the signer’s computer. If a certificate is unknown and it matters, ask the signer.
          </p>
        </div>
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
                  @click="openTool(explainFinding(f).tool!, files, explainFinding(f).values)"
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
  flex: 1 0 auto;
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
.pages {
  grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
}

.wait {
  width: 90px;
  align-self: center;
}
.row p {
  align-self: center;
}
.sign {
  gap: 14px;
}
.sign + .sign {
  padding-top: 14px;
  border-top: 1px solid var(--line);
}
.trusted {
  gap: 10px;
  padding-top: 14px;
  border-top: 1px solid var(--line);
}
.trusted .btn {
  justify-self: start;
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
.facts {
  margin: 0;
}
@media (min-width: 1000px) {
  .facts {
    grid-template-columns: repeat(2, max-content minmax(0, 1fr));
  }
}
dt {
  color: var(--muted);
}
dd {
  overflow-wrap: anywhere;
}
</style>
