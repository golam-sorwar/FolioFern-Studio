import { search, type Ask } from './find';
self.onmessage = (e: MessageEvent<Ask>) => {
  self.postMessage(search(e.data));
};
