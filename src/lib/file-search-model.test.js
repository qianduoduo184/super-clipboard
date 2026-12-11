import test from 'node:test';
import assert from 'node:assert/strict';
import {rememberDirectory, currentFileResponse, filePageOffset, fileSize} from './file-search-model.js';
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
