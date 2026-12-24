import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('Windows webview disables Tauri drag-drop so HTML5 drag events work', async () => {
  const config = JSON.parse(await readFile(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.app.windows[0].dragDropEnabled, false);
});

test('main window allows the glass material to reveal the desktop', async () => {
  const config = JSON.parse(await readFile(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.app.windows[0].transparent, true);
});

test('main window configuration stays compatible with the installed Tauri CLI schema', async () => {
  const [config, schema] = await Promise.all([
    readFile(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8').then(JSON.parse),
    readFile(new URL('../node_modules/@tauri-apps/cli/config.schema.json', import.meta.url), 'utf8').then(JSON.parse),
  ]);
  const windowSchema = schema.definitions.WindowConfig;
  assert.equal(windowSchema.additionalProperties, false);
  for (const window of config.app.windows) {
    for (const key of Object.keys(window)) {
      assert.ok(Object.hasOwn(windowSchema.properties, key), `Installed Tauri CLI rejects window property: ${key}`);
    }
  }
});
