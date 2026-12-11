export function previewScale(mode, availableWidth, naturalWidth) {
  if (mode === 'fit') return Math.max(1, availableWidth) / Math.max(1, naturalWidth);
  if (mode === 'actual') return 1;
  const scale = Number(mode);
  return Number.isFinite(scale) ? Math.max(0.25, Math.min(4, scale)) : 1;
}

export function pdfCanvasSize(width, height, deviceRatio) {
  const ratio = Math.min(
    Math.max(1, Number(deviceRatio) || 1),
    8192 / Math.max(1, width),
    8192 / Math.max(1, height),
    Math.sqrt(16_000_000 / Math.max(1, width * height)),
  );
  return { ratio, width: Math.ceil(width * ratio), height: Math.ceil(height * ratio) };
}
