import { createApp } from 'vue';
import { typing } from './lib/shortcuts';
import { startUpdates } from './lib/updates';
import App from './App.vue';
import { report, start } from './lib/store';
import './styles/base.css';

const app = createApp(App);
app.config.errorHandler = (e) => {
  if (import.meta.env.DEV) console.error(e);
  report(e);
};
app.mount('#app');
void start().then(startUpdates).catch(report);

// The web view's own menu offers Reload, which would drop unsaved work. Text boxes keep theirs for spelling and paste.
addEventListener('contextmenu', (e) => {
  if (!typing(e.target)) e.preventDefault();
});
