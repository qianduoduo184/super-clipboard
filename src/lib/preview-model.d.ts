export type PreviewZoom = 'fit' | 'actual' | '0.75' | '1.5' | '2' | '3';
export function previewScale(mode: string, availableWidth: number, naturalWidth: number): number;
export const PREVIEW_PIXEL_BUDGET: number;
export function pdfCanvasSize(width: number, height: number, deviceRatio: number, pixelBudget?: number): {ratio: number; width: number; height: number};
export const TEXT_PREVIEW_CHUNK_SIZE: number;
export function textPreviewPage(content: string, page: number): {text: string; page: number; pageCount: number};
