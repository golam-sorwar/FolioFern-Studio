<script setup lang="ts">
import type { Options } from '@/lib/studio/document';
import type { Mode } from '@/lib/studio/engine';
defineProps<{ mode: Mode }>();
const o = defineModel<Options>({ required: true });
</script>
<template>
  <div class="opts">
    <template v-if="mode === 'Format' || mode === 'Table' || (mode === 'Convert' && ['json', 'jsonl', 'csv'].includes(o.to))">
      <label v-if="mode === 'Format' || (mode === 'Convert' && o.to === 'json')"
        >Indent
        <select v-model.number="o.indent">
          <option :value="0">Tab</option>
          <option v-for="n in 8" :key="n" :value="n">{{ n }} spaces</option>
        </select></label
      >
      <label
        >Lines
        <select v-model="o.eol">
          <option>LF</option>
          <option>CRLF</option>
        </select></label
      >
      <label><input v-model="o.newline" type="checkbox" /> Final newline</label>
    </template>
    <template v-if="mode === 'Format'">
      <label
        >Key order
        <select v-model="o.order">
          <option>Preserve</option>
          <option>Ascending</option>
          <option>Descending</option>
        </select></label
      >
      <label><input v-model="o.recursive" type="checkbox" /> Sort nested keys</label>
      <label><input v-model="o.inline" type="checkbox" /> Short arrays inline</label>
      <label
        >Unicode
        <select v-model="o.unicode">
          <option>Preserve</option>
          <option>Escape</option>
          <option>Unescape</option>
        </select></label
      >
    </template>
    <template v-if="mode === 'Compare'">
      <template v-if="o.compare === 'Semantic'">
        <label>Match arrays by <input v-model="o.matchKey" placeholder="Key, e.g. id" /></label>
        <label v-if="!o.matchKey"><input v-model="o.patch" type="checkbox" /> Export JSON Patch (replace root)</label>
      </template>
      <label v-else><input v-model="o.ignoreSpace" type="checkbox" /> Ignore whitespace outside strings</label>
    </template>
    <template v-if="(mode === 'Convert' && [o.from, o.to].includes('csv')) || mode === 'Table'">
      <label
        >Delimiter
        <select v-model="o.delimiter">
          <option value=",">Comma</option>
          <option value=";">Semicolon</option>
          <option :value="'\t'">Tab</option>
          <option value="|">Pipe</option>
        </select></label
      >
      <label><input type="checkbox" v-model="o.header" /> Header row</label>
      <template v-if="o.from === 'json' || mode === 'Table'"
        ><label><input type="checkbox" v-model="o.flatten" /> Flatten objects</label
        ><label>Null as <input v-model="o.nullText" maxlength="32" placeholder="Blank" /></label
      ></template>
    </template>
    <label v-if="mode === 'Convert' && o.to === 'xml'">XML root <input v-model="o.root" maxlength="80" /></label>
    <template v-if="mode === 'Generate Code'">
      <template v-if="o.target === 'TypeScript'">
        <label><input type="checkbox" v-model="o.alias" /> Type alias</label>
        <label><input type="checkbox" v-model="o.immutable" /> Readonly fields</label>
      </template>
      <label v-if="['TypeScript', 'Dart'].includes(o.target)"><input type="checkbox" v-model="o.nested" /> Nested models</label>
      <template v-if="['Dart', 'PHP'].includes(o.target)">
        <label
          >Field names
          <select v-model="o.casing">
            <option>Original</option>
            <option>camelCase</option>
            <option>snake_case</option>
          </select></label
        >
        <label
          ><input type="checkbox" v-model="o.methods" />
          {{ o.target === 'Dart' ? 'fromJson / toJson' : 'fromArray / toArray' }}</label
        >
        <label v-if="o.target === 'Dart'"><input type="checkbox" v-model="o.copyWith" /> copyWith</label>
        <label v-else>Namespace <input v-model="o.namespace" placeholder="App\Models" /></label>
      </template>
      <template v-if="o.target === 'SQL INSERT'">
        <label
          >Dialect
          <select v-model="o.dialect">
            <option>PostgreSQL</option>
            <option>MySQL</option>
            <option>SQLite</option>
          </select></label
        >
        <label
          >Statements
          <select v-model="o.sql">
            <option>Insert</option>
            <option>Create</option>
            <option>Both</option>
          </select></label
        >
        <label v-if="o.sql !== 'Insert'">Primary key <input v-model="o.primary" placeholder="Optional" /></label>
      </template>
    </template>
    <slot />
    <label v-if="mode === 'Format'" class="schema"
      >Local JSON Schema · 2020-12 subset (type, properties, required, items, additionalProperties)
      <textarea v-model="o.schema" placeholder="Paste an optional schema…" rows="3" spellcheck="false" />
    </label>
  </div>
</template>
<style scoped>
.opts {
  display: contents;
}
.schema {
  flex-basis: 100%;
  flex-wrap: wrap;
}
.schema textarea {
  width: 100%;
  resize: vertical;
}
</style>
