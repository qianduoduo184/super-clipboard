import test from 'node:test';
import assert from 'node:assert/strict';
import {createShortcutRecorder} from './shortcut-recorder.js';

const key = (timeStamp, options = {}) => ({key: 'Control', code: 'ControlLeft', timeStamp, ...options});
const tap = (recorder, time, options) => {
  assert.equal(recorder.record(key(time, options), 'keydown'), null);
  return recorder.record(key(time + 50, options), 'keyup');
};

test('Ctrl double tap records after two complete presses and supports right Ctrl', () => {
  for (const code of ['ControlLeft', 'ControlRight']) {
    const recorder = createShortcutRecorder();
    assert.equal(tap(recorder, 0, {code}), null);
    assert.equal(tap(recorder, 200, {code}), 'Ctrl+Ctrl');
    assert.equal(tap(recorder, 300, {code}), null);
  }
});

test('slow taps, held Ctrl, keyboard repeat and Ctrl+C cannot produce false gestures', () => {
  const recorder = createShortcutRecorder();
  assert.equal(tap(recorder, 0), null);
  assert.equal(tap(recorder, 600), null);
  recorder.record(key(700), 'keydown');
  recorder.record(key(750, {repeat: true}), 'keydown');
  assert.equal(recorder.record(key(1100), 'keyup'), null);
  assert.equal(tap(recorder, 1200), null);
  recorder.record(key(1300), 'keydown');
  recorder.record(key(1310, {key: 'c', code: 'KeyC'}), 'keydown');
  recorder.record(key(1320, {key: 'c', code: 'KeyC'}), 'keyup');
  assert.equal(recorder.record(key(1330), 'keyup'), null);
  assert.equal(tap(recorder, 1400), null);
});

test('other modifiers and changing capture target clear the pending gesture', () => {
  const recorder = createShortcutRecorder();
  assert.equal(tap(recorder, 0, {shiftKey: true}), null);
  assert.equal(tap(recorder, 200, {shiftKey: true}), null);
  assert.equal(tap(recorder, 400), null);
  recorder.reset();
  assert.equal(tap(recorder, 500), null);
});
