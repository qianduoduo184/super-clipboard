export function calculateVirtualWindow({
  itemCount,
  scrollTop,
  itemHeight,
  viewportHeight,
  overscan = 2,
}) {
  if (itemCount <= 0) {
    return { startIndex: 0, endIndex: 0, offsetTop: 0 };
  }

  const firstVisible = Math.floor(scrollTop / itemHeight);
  const visibleCount = Math.ceil(viewportHeight / itemHeight);
  const startIndex = Math.max(0, firstVisible - overscan);
  const endIndex = Math.min(itemCount, firstVisible + visibleCount + overscan);

  return {
    startIndex,
    endIndex,
    offsetTop: startIndex * itemHeight,
  };
}

export function calculateVariableVirtualWindow({cumulativeHeights, scrollTop, viewportHeight, overscan = 3}) {
  const count = cumulativeHeights.length - 1;
  if (count <= 0) return {startIndex: 0, endIndex: 0, offsetTop: 0};
  const bound = (value, upper) => {
    let low = 0, high = count + 1;
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      if (cumulativeHeights[middle] < value || (upper && cumulativeHeights[middle] === value)) low = middle + 1;
      else high = middle;
    }
    return low;
  };
  const top = Math.max(0, scrollTop);
  const first = Math.min(count - 1, Math.max(0, bound(top, true) - 1));
  const startIndex = Math.max(0, first - overscan);
  const endIndex = Math.min(count, Math.max(first + 1, bound(top + Math.max(0, viewportHeight), false)) + overscan);
  return {startIndex, endIndex, offsetTop: cumulativeHeights[startIndex]};
}

export function moveSelection(ids, currentId, direction) {
  if (ids.length === 0) {
    return undefined;
  }

  const currentIndex = ids.indexOf(currentId);
  if (currentIndex === -1) {
    return ids[0];
  }

  const delta = direction === 'down' ? 1 : -1;
  const nextIndex = Math.min(ids.length - 1, Math.max(0, currentIndex + delta));
  return ids[nextIndex];
}

export function mergeHistoryPage(current, incoming) {
  const seen = new Set(current.map((item) => item.id));
  return current.concat(incoming.filter((item) => !seen.has(item.id)));
}

// Evict complete pages so their starting cursors can reload them in either
// direction. Keep one page even when an unusually large metadata field exceeds
// the byte budget; search summaries have a separate content limit.
export function boundHistoryPages(pages, direction = 'next', maxItems = 500, maxBytes = 2 * 1024 * 1024) {
  const kept = [...pages], removed = [];
  const sizes = pages.map(page => ({items: page.items.length, bytes: JSON.stringify(page.items).length * 2}));
  let count = sizes.reduce((sum, size) => sum + size.items, 0);
  let bytes = sizes.reduce((sum, size) => sum + size.bytes, 0);
  while (kept.length > 1 && (count > maxItems || bytes > maxBytes)) {
    const page = direction === 'next' ? kept.shift() : kept.pop();
    const size = direction === 'next' ? sizes.shift() : sizes.pop();
    removed.push(page); count -= size.items; bytes -= size.bytes;
  }
  return {pages: kept, removed};
}

export function shouldLoadNextHistoryPage({
  scrollTop,
  clientHeight,
  scrollHeight,
  hasNextPage,
  loading,
  threshold = 200,
}) {
  if (!hasNextPage || loading) return false;
  return scrollTop + clientHeight >= scrollHeight - threshold;
}
