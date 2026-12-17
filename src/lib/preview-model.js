export function previewScale(mode, availableWidth, naturalWidth) {
  if (mode === 'fit') return Math.max(1, availableWidth) / Math.max(1, naturalWidth);
  if (mode === 'actual') return 1;
  const scale = Number(mode);
  return Number.isFinite(scale) ? Math.max(0.25, Math.min(4, scale)) : 1;
}

export const PREVIEW_PIXEL_BUDGET = 4_000_000;

export function pdfCanvasSize(width, height, deviceRatio, pixelBudget = PREVIEW_PIXEL_BUDGET) {
  const ratio = Math.min(
    Math.max(1, Number(deviceRatio) || 1),
    8192 / Math.max(1, width),
    8192 / Math.max(1, height),
    Math.sqrt(pixelBudget / Math.max(1, width * height)),
  );
  return { ratio, width: Math.max(1, Math.floor(width * ratio)), height: Math.max(1, Math.floor(height * ratio)) };
}

export const TEXT_PREVIEW_CHUNK_SIZE = 16_384;

// Move a boundary past a high surrogate so page concatenation preserves Unicode.
function textBoundary(content, index) {
  if (index > 0 && index < content.length && /[\uD800-\uDBFF]/.test(content[index - 1])) return index + 1;
  return index;
}

export function textPreviewPage(content, requestedPage) {
  const pageCount = Math.max(1, Math.ceil(content.length / TEXT_PREVIEW_CHUNK_SIZE));
  const page = Math.max(0, Math.min(pageCount - 1, Math.trunc(requestedPage) || 0));
  const start = textBoundary(content, page * TEXT_PREVIEW_CHUNK_SIZE);
  const end = textBoundary(content, Math.min(content.length, (page + 1) * TEXT_PREVIEW_CHUNK_SIZE));
  return {text: content.slice(start, end), page, pageCount};
}
