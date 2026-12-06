export const BED_SIZE = { single: [0.91, 1.9], queen: [1.52, 1.9], king: [1.83, 1.9] } as const;
export type BedSize = keyof typeof BED_SIZE;
