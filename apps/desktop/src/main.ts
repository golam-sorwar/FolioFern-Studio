import { createApp } from 'vue';
import { typing } from './lib/shortcuts';
import { startUpdates } from './lib/updates';
import App from './App.vue';
import CaptureController from './views/CaptureController.vue';
import { report, start } from './lib/store';
import './styles/base.css';

const controllerWindow = new URLSearchParams(location.search).get('window') === 'capture-controller';

const app = createApp(controllerWindow ? CaptureController : App);
app.config.errorHandler = (e) => {
  if (import.meta.env.DEV) console.error(e);
  if (!controllerWindow) report(e);
};
app.mount('#app');
if (!controllerWindow) {
  void start().then(startUpdates).catch(report);
}

// The web view's own menu offers Reload, which would drop unsaved work. Text boxes keep theirs for spelling and paste.
addEventListener('contextmenu', (e) => {
  if (!typing(e.target)) e.preventDefault();
});
