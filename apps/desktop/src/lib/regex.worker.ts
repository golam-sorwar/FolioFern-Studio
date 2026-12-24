import { testRegexBounded } from './regex';
self.onmessage = (e: MessageEvent<{ pattern: string; text: string; flags: string }>) => {
  self.postMessage(testRegexBounded(e.data.pattern, e.data.text, e.data.flags));
};
