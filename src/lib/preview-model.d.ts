export type PreviewZoom = 'fit' | 'actual' | '0.75' | '1.5' | '2' | '3';
export function previewScale(mode: string, availableWidth: number, naturalWidth: number): number;
export function pdfCanvasSize(width: number, height: number, deviceRatio: number): {ratio: number; width: number; height: number};
