export type VirtualWindowInput = {
  itemCount: number;
  scrollTop: number;
  itemHeight: number;
  viewportHeight: number;
  overscan?: number;
};

export type VirtualWindow = {
  startIndex: number;
  endIndex: number;
  offsetTop: number;
};

export function calculateVirtualWindow(input: VirtualWindowInput): VirtualWindow;
export function calculateVariableVirtualWindow(input: {cumulativeHeights: number[]; scrollTop: number; viewportHeight: number; overscan?: number}): VirtualWindow;

export function moveSelection(
  ids: string[],
  currentId: string | undefined,
  direction: 'up' | 'down',
): string | undefined;

export function mergeHistoryPage<T extends { id: string }>(current: T[], incoming: T[]): T[];
export function boundHistoryPages<T extends {items: unknown[]}>(pages: T[], direction?: 'next' | 'previous', maxItems?: number, maxBytes?: number): {pages: T[]; removed: T[]};

export type NextHistoryPageInput = {
  scrollTop: number;
  clientHeight: number;
  scrollHeight: number;
  hasNextPage: boolean;
  loading: boolean;
  threshold?: number;
};

export function shouldLoadNextHistoryPage(input: NextHistoryPageInput): boolean;
