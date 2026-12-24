import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
const read = path => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const config = JSON.parse(read('src-tauri/tauri.conf.json'));
const main = JSON.parse(read('src-tauri/capabilities/default.json'));
const auxiliary = JSON.parse(read('src-tauri/capabilities/auxiliary.json'));

test('main window can read the native version without broad app permissions', () => {
  assert(main.permissions.includes('core:app:allow-version'));
  assert(!main.permissions.includes('core:app:default'));
});

test('application ACL covers exactly the registered production commands', () => {
  const handler = read('src-tauri/src/main.rs').split('.invoke_handler(tauri::generate_handler![')[1].split('])')[0];
  const commands = [...handler.matchAll(/commands::([a-z_]+)/g)].map(m=>m[1]).sort();
  const manifest = [...read('src-tauri/src/ipc_commands.rs').matchAll(/"([a-z_]+)"/g)].map(m=>m[1]).sort();
  assert.deepEqual(manifest, commands);
  assert.deepEqual(main.windows, ['main']);
  assert.deepEqual(main.permissions.filter(p=>p.startsWith('allow-')).sort(), commands.map(c=>`allow-${c.replaceAll('_','-')}`).sort());
  assert.match(read('src-tauri/build.rs'), /AppManifest::new\(\)\.commands/);
});
test('auxiliary windows cannot migrate, mutate history/settings or connect to sync services', () => {
  assert.deepEqual(auxiliary.windows, ['sticker-*', 'edge-dock']);
  assert.deepEqual(auxiliary.permissions.filter(p=>p.startsWith('allow-')).sort(), ['allow-close-auxiliary-window','allow-get-settings','allow-get-sticker','allow-open-from-dock','allow-set-sticker-options']);
  for (const capability of [main, auxiliary]) {
    assert(!capability.permissions.some(p=>/^(opener|updater|autostart|global-shortcut):/.test(p)));
    assert(!capability.permissions.includes('core:default'));
    assert(!capability.permissions.includes('core:event:allow-emit'));
  }
});
test('CSP only permits bundled scripts, local preview/IPC and scoped managed blobs', () => {
  const csp = config.app.security.csp;
  assert.match(csp, /default-src 'none'/);
  assert.match(csp, /script-src 'self';/);
  assert(!csp.includes('unsafe-eval'));
  assert.match(csp, /object-src 'none'/);
  assert.match(csp, /frame-src 'none'/);
  assert.deepEqual(config.app.security.assetProtocol.scope, []);
  const startup = read('src-tauri/src/main.rs');
  assert.match(startup, /allow_directory\(&blob_dir, false\)/);
  assert(!startup.includes('allow_directory(&app_data'));
});
