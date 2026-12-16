import test from 'node:test';
import assert from 'node:assert/strict';
import {fileIconDescriptor} from './file-icon-model.js';

test('common file extensions get distinct file types and readable badges', () => {
  const cases = [
    ['docx', 'word'], ['odt', 'word'], ['xlsx', 'spreadsheet'], ['csv', 'spreadsheet'],
    ['pptx', 'presentation'], ['pdf', 'pdf'], ['txt', 'text'], ['log', 'log'], ['xlog', 'log'],
    ['md', 'markdown'], ['png', 'image'], ['svg', 'image'], ['heic', 'image'],
    ['mp3', 'audio'], ['mp4', 'video'], ['zip', 'archive'], ['7z', 'archive'],
    ['ts', 'code'], ['tsx', 'code'], ['rs', 'code'], ['json', 'data'], ['jsonl', 'data'], ['yml', 'data'],
    ['ini', 'config'], ['ps1', 'script'], ['py', 'script'], ['exe', 'executable'],
    ['dll', 'executable'], ['iso', 'disk'], ['sqlite', 'database'], ['ttf', 'font'], ['lnk', 'shortcut'],
  ];
  for (const [extension, kind] of cases) {
    const icon = fileIconDescriptor({name: `sample.${extension}`, extension});
    assert.equal(icon.kind, kind, extension);
    assert.equal(icon.badge, extension.toUpperCase().slice(0, 4), extension);
  }
});

test('extension metadata is normalized and missing metadata falls back to the filename', () => {
  assert.equal(fileIconDescriptor({extension: ' .DOCX '}).kind, 'word');
  assert.equal(fileIconDescriptor({name: 'settings.JSON'}).kind, 'data');
  assert.equal(fileIconDescriptor({name: 'archive.tar.GZ'}).kind, 'archive');
  assert.equal(fileIconDescriptor({name: 'photo.txt', extension: 'png'}).kind, 'image');
  assert.equal(fileIconDescriptor({name: 'C:\\folder.with.dot\\README'}).kind, 'file');
  assert.equal(fileIconDescriptor({name: '.env'}).kind, 'config');
  assert.equal(fileIconDescriptor({name: '.gitignore'}).kind, 'config');
});

test('directories override extensions and unknown files keep a safe fallback', () => {
  assert.deepEqual(fileIconDescriptor({name: 'folder.zip', extension: 'zip', isDirectory: true}),
    {kind: 'folder', label: '文件夹', extension: '', badge: ''});
  assert.deepEqual(fileIconDescriptor({name: '__sentry-breadcrumb2'}),
    {kind: 'file', label: '文件', extension: '', badge: ''});
  assert.equal(fileIconDescriptor({name: '.unknown'}).badge, '');
  assert.equal(fileIconDescriptor({name: 'trailing.'}).badge, '');
  const unknown = fileIconDescriptor({extension: 'unrecognized'});
  assert.equal(unknown.kind, 'file'); assert.equal(unknown.badge, 'UNRE');
  assert.equal(unknown.extension, 'unrecognized');
  assert.equal(fileIconDescriptor({extension: '😀😀😀😀😀'}).badge, '😀😀😀😀');
});
