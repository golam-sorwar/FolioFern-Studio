import { processDocument, type Request } from './engine';
self.onmessage = (event: MessageEvent<Request>) => self.postMessage(processDocument(event.data));
