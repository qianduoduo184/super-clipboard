import test from 'node:test';
import assert from 'node:assert/strict';
import {contentActions,maskPreview,numberPasteIndex,structuredQuery,windowLifecycle} from './productivity.js';
test('Ctrl digits follow displayed rows while plain digits remain input',()=>{
  assert.equal(numberPasteIndex({key:'3',ctrlKey:true}),2);
  assert.equal(numberPasteIndex({key:'3',ctrlKey:false}),null);
  assert.equal(numberPasteIndex({key:'3',ctrlKey:true,altKey:true}),null);
});
test('actions preserve original text and never open unsafe schemes',()=>{
  const original='https://example.com/page?utm_source=x&keep=1';
  const actions=contentActions(original);assert.equal(actions.find(a=>a.kind==='clean-url').value,'https://example.com/page?keep=1');
  assert.equal(contentActions('javascript:alert(1)').some(a=>a.kind==='open-url'),false);
  assert.equal(contentActions('{"a":1}').find(a=>a.kind==='json').value,'{\n  "a": 1\n}');
  assert.equal(contentActions('#ff00aa').find(a=>a.kind==='color').value,'#ff00aa');
});
test('query quotes values and ignores empty filters',()=>{
  assert.equal(structuredQuery('hello',{app:'Office WPS',tag:'工作',note:'',from:'2026-12-15',to:''}),'hello app:"Office WPS" tag:"工作" from:"2026-12-15"');
});
test('preview masking is distinct from record encryption',()=>{
  assert.equal(maskPreview('password=abcdef and test@example.com',true),'password=•••• and ••••@••••');
  assert.equal(maskPreview('secret',false),'secret');
});
test('hidden lifecycle reclaims only after a delay',()=>{
  assert.equal(windowLifecycle(false,31000),'reclaim');assert.equal(windowLifecycle(false,1000),'hidden');assert.equal(windowLifecycle(true,90000),'active');
});
