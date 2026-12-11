import test from 'node:test';
import assert from 'node:assert/strict';
import {rememberDirectory, currentFileResponse, defaultFileSearchSettings, filePageOffset, fileRowHeight, fileSize} from './file-search-model.js';
import {calculateVirtualWindow} from './history-ui.js';
test('recent directories deduplicate Windows paths and stay bounded', () => {
  assert.deepEqual(rememberDirectory(['C:\\Docs', 'D:\\Work'], 'c:\\docs'), ['c:\\docs', 'D:\\Work']);
  assert.equal(rememberDirectory(Array.from({length: 20}, (_, n) => `C:\\${n}`), 'D:\\new').length, 10);
});
test('stale search and preview results are rejected', () => {
  assert.equal(currentFileResponse(4, {requestId: 3}), false);
  assert.equal(currentFileResponse(4, {requestId: 4}), true);
});
test('pagination clamps empty lists and out of range pages', () => {
  assert.equal(filePageOffset(99, 0), 0);
  assert.equal(filePageOffset(99, 101), 100);
  assert.equal(filePageOffset('invalid', 101), 0);
});
test('unknown metadata stays unknown rather than becoming zero', () => {
  assert.equal(fileSize(null), '未知'); assert.equal(fileSize(0), '0 B'); assert.equal(fileSize(1048576), '1.0 MiB');
});
test('compact file results show more rows and keep virtual offsets aligned', () => {
  assert.equal(defaultFileSearchSettings().compact_results, true);
  const compact = calculateVirtualWindow({itemCount: 50, scrollTop: 0, viewportHeight: 300, itemHeight: fileRowHeight(true), overscan: 0});
  const regular = calculateVirtualWindow({itemCount: 50, scrollTop: 0, viewportHeight: 300, itemHeight: fileRowHeight(false), overscan: 0});
  assert.ok(compact.endIndex > regular.endIndex);
  const scrolled = calculateVirtualWindow({itemCount: 50, scrollTop: 600, viewportHeight: 300, itemHeight: fileRowHeight(true), overscan: 0});
  assert.equal(scrolled.startIndex, 10);
  assert.equal(scrolled.offsetTop, 600);
});
