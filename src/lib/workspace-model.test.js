import test from 'node:test';
import assert from 'node:assert/strict';
import {fileRowHeight} from './file-search-model.js';
import {workspaceRowHeight, searchFields, updateSearchFields} from './workspace-model.js';

test('both workspaces use identical virtual row geometry for each density', () => {
  assert.equal(fileRowHeight(true), workspaceRowHeight('compact'));
  assert.equal(fileRowHeight(false), workspaceRowHeight('comfortable'));
  assert.equal(fileRowHeight(true), 64);
  assert.equal(fileRowHeight(false), 80);
});
test('editing structured filters keeps free text and unrelated search operators', () => {
  const query = 'hello "quoted phrase" app:"Office WPS" tag:旧标签 re:"[a-z]+"';
  assert.equal(searchFields(query).app, 'Office WPS');
  const updated = updateSearchFields(query, {app: 'Notepad.exe', tag: '工作 项目', from: '2026-12-18'});
  assert.deepEqual(searchFields(updated), {app:'Notepad.exe', tag:'工作 项目', from:'2026-12-18'});
  assert.ok(updated.includes('hello "quoted phrase"'));
  assert.ok(updated.includes('re:"[a-z]+"'));
  assert.ok(!updated.includes('旧标签'));
  assert.equal(updateSearchFields(updated, {app:'',tag:'',from:''}), 'hello "quoted phrase" re:"[a-z]+"');
});
