import test from 'node:test';
import assert from 'node:assert/strict';
import { applyAppearance, defaultAppearance, normalizeAppearance } from './appearance.js';
import { mergeSettings } from './settings-model.js';

test('legacy settings use the standard theme while retaining glass preferences', () => {
  assert.deepEqual(mergeSettings({}).appearance, { theme: 'standard', transparency: 50, blur: 24, motion: true });
  assert.deepEqual(mergeSettings({ appearance: { blur: 0, motion: false } }).appearance,
    { theme: 'standard', transparency: 50, blur: 0, motion: false });
  assert.deepEqual(mergeSettings({ appearance: { transparency: 0 } }).appearance,
    { theme: 'standard', transparency: 0, blur: 24, motion: true });
  const first = defaultAppearance();
  first.blur = 40;
  assert.equal(defaultAppearance().blur, 24);
});

test('appearance rejects nonnumeric values and bounds the rendering budget', () => {
  assert.deepEqual(normalizeAppearance({ transparency: -1, blur: 100, motion: false }),
    { theme: 'standard', transparency: 0, blur: 40, motion: false });
  assert.deepEqual(normalizeAppearance({ transparency: 150, blur: 2.7 }),
    { theme: 'standard', transparency: 90, blur: 3, motion: true });
  assert.deepEqual(normalizeAppearance({ transparency: NaN, blur: Infinity, motion: 'false' }), defaultAppearance());
  assert.deepEqual(normalizeAppearance(null), defaultAppearance());
  assert.equal(normalizeAppearance({theme: 'glass'}).theme, 'glass');
  assert.equal(normalizeAppearance({theme: 'unknown'}).theme, 'standard');
});

test('transparency controls the material rather than fading text or the whole window', t => {
  const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
  const properties = {};
  const root = { dataset: {}, style: { setProperty: (key, value) => { properties[key] = value; } } };
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { documentElement: root } });
  t.after(() => {
    if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
    else delete globalThis.document;
  });
  applyAppearance();
  assert.equal(root.dataset.appearance, 'standard');
  assert.deepEqual(properties, { '--glass-opacity': '0.5', '--glass-blur': '24px' });
  applyAppearance({ theme: 'glass', transparency: 90, blur: 0, motion: false });
  assert.equal(root.dataset.appearance, 'glass');
  assert.equal(properties['--glass-opacity'], '0.1');
  assert.equal(properties['--glass-blur'], '0px');
  assert.equal(root.dataset.motion, 'false');
  applyAppearance({ transparency: 0 });
  assert.equal(root.dataset.appearance, 'standard');
  assert.equal(properties['--glass-opacity'], '1');
});
