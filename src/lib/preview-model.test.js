import assert from 'node:assert/strict';
import test from 'node:test';
import {pdfCanvasSize, previewScale, textPreviewPage, TEXT_PREVIEW_CHUNK_SIZE} from './preview-model.js';

test('actual size and numeric zoom are independent of panel width', () => {
  assert.equal(previewScale('fit', 300, 1200), 0.25);
  assert.equal(previewScale('fit', 600, 1200), 0.5);
  assert.equal(previewScale('actual', 300, 1200), 1);
  assert.equal(previewScale('2', 300, 1200), 2);
});

test('high DPI PDF rendering retains CSS size while increasing backing pixels', () => {
  const canvas = pdfCanvasSize(300, 400, 2);
  assert.deepEqual(canvas, {ratio: 2, width: 600, height: 800});
  assert.equal(canvas.width / canvas.ratio, 300);
});

test('large PDF zoom keeps canvas allocation bounded', () => {
  const canvas = pdfCanvasSize(4000, 6000, 3);
  assert.ok(canvas.width <= 8192 && canvas.height <= 8192);
  assert.ok(canvas.width * canvas.height <= 4_000_000);
  assert.equal(previewScale('invalid', 300, 1000), 1);
});

test('preview canvas budgets hold for high DPI and very tall images', () => {
  for (const [width, height, dpi] of [[1800, 2400, 2], [760, 40000, 3], [9000, 10, 3], [1, 12000, 2]]) {
    const canvas = pdfCanvasSize(width, height, dpi);
    assert.ok(canvas.width <= 8192 && canvas.height <= 8192);
    assert.ok(canvas.width * canvas.height <= 4_000_000);
  }
});

test('long text pages reconstruct the entire content without splitting Unicode pairs', () => {
  const content = '中'.repeat(TEXT_PREVIEW_CHUNK_SIZE - 1) + '😀' + 'X'.repeat(TEXT_PREVIEW_CHUNK_SIZE * 2);
  const count = textPreviewPage(content, 0).pageCount;
  const slices = Array.from({length: count}, (_, page) => textPreviewPage(content, page).text);
  assert.equal(slices.join(''), content);
  assert.ok(slices.every(slice => slice.length <= TEXT_PREVIEW_CHUNK_SIZE + 1));
  assert.equal(textPreviewPage(content, -1).page, 0);
  assert.equal(textPreviewPage(content, 999).page, count - 1);
  assert.equal(textPreviewPage('', 999).text, '');
});
