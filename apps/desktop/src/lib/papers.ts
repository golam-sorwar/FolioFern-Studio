/** Sizes of paper in points, upright. */
export const papers: Record<string, [number, number]> = {
  a4: [595.28, 841.89],
  letter: [612, 792],
  legal: [612, 1008],
  a3: [841.89, 1190.55],
  a5: [419.53, 595.28],
  square: [595.28, 595.28],
};
/** Names for a list. */
export const paperNames: [string, string][] = [
  ['a4', 'A4'],
  ['letter', 'US Letter'],
  ['legal', 'US Legal'],
  ['a3', 'A3'],
  ['a5', 'A5'],
  ['square', 'Square'],
];
