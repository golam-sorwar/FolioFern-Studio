<script setup lang="ts">
import { ref } from 'vue';
import { call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { locked, report } from '@/lib/store';
import ModalDialog from './ModalDialog.vue';
const password = ref(''),
  busy = ref(false);
async function go() {
  const l = locked.value;
  if (!l || !password.value) return;
  busy.value = true;
  try {
    const r = await call('inspect', { handle: l.file.handle, password: password.value });
    password.value = '';
    l.done(r);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog
    v-if="locked"
    :key="locked.file.handle"
    title="This file is protected"
    @close="
      password = '';
      locked.done(null);
    "
  >
    <form class="stack" @submit.prevent="go">
      <p class="muted">
        Enter the password for <strong class="selectable">{{ locked.file.name }}</strong>. It is used only while the app is open
        and is never stored.
      </p>
      <label class="field"
        ><span class="label">Password</span
        ><input
          v-model="password"
          class="input"
          type="password"
          autofocus
          autocomplete="off"
          :aria-invalid="locked.error.code === 'wrongPassword' || undefined"
      /></label>
      <span v-if="locked.error.code === 'wrongPassword'" class="bad" role="alert"
        >{{ explain(locked.error).title }}. {{ explain(locked.error).next }}</span
      >
      <div class="actions">
        <button
          type="button"
          class="btn"
          @click="
            password = '';
            locked.done(null);
          "
        >
          Skip this file</button
        ><button type="submit" class="btn primary" :disabled="busy || !password">Open</button>
      </div>
    </form>
  </ModalDialog>
</template>
