/** Something that can be done to an open document, offered in the bars, by typing `/` and in the search box. */
import type { IconName } from '@/lib/icons';
export interface Act {
  id: string;
  group: 'Blocks' | 'Drawings' | 'Text' | 'Lines' | 'Table' | 'Document' | 'View';
  label: string;
  icon: IconName;
  /** Other words people look for. */
  words?: string;
  run: () => void;
}
