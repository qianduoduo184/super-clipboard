import assert from 'node:assert/strict';
import test from 'node:test';
import {pdfCanvasSize, previewScale} from './preview-model.js';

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
  assert.ok(canvas.width * canvas.height < 16_020_000);
  assert.equal(previewScale('invalid', 300, 1000), 1);
});
