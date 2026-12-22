import { createApp } from 'vue';
import App from './App.vue';
import { report, start } from './lib/store';
import './styles/base.css';

const app = createApp(App);
app.config.errorHandler = (e) => {
  if (import.meta.env.DEV) console.error(e);
  report(e);
};
app.mount('#app');
void start();
