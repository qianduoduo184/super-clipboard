import test from 'node:test';
import assert from 'node:assert/strict';
import {
  applyThemeMode,
  createDefaultSettings,
  formatShortcutFromEvent,
  getErrorMessage,
  mergeSettings,
  shouldCheckForUpdatesToday,
  shouldClearHistory,
  settingsStatusTone,
  toLocalDateString,
  updateSettingValue,
  validateShortcut,
} from './settings-model.js';

test('settings feedback distinguishes failures and pending work from saved settings', () => {
  assert.equal(settingsStatusTone('正在保存设置…'), 'pending');
  assert.equal(settingsStatusTone('设置已保存'), 'success');
  assert.equal(settingsStatusTone('设置已从本地配置载入'), 'success');
  assert.equal(settingsStatusTone('Everything 程序路径已保存'), 'success');
  assert.equal(settingsStatusTone('已恢复自动检测 Everything 安装位置'), 'success');
  assert.equal(settingsStatusTone('保存失败：磁盘空间不足，当前设置未更改'), 'error');
  assert.equal(settingsStatusTone('未连接 Tauri 后端，当前为本地预览设置'), 'warning');
  assert.equal(settingsStatusTone('已取消导入'), 'neutral');
});

function themeEnvironment(t, systemDark = false) {
  const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
  const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
  const root = { dataset: {}, style: {} };
  const listeners = new Set();
  const media = {
    matches: systemDark,
    addEventListener(type, listener) {
      assert.equal(type, 'change');
      listeners.add(listener);
    },
    removeEventListener(type, listener) {
      assert.equal(type, 'change');
      listeners.delete(listener);
    },
  };
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { documentElement: root } });
  Object.defineProperty(globalThis, 'window', {
    configurable: true,
    value: { matchMedia(query) { assert.equal(query, '(prefers-color-scheme: dark)'); return media; } },
  });
  t.after(() => {
    applyThemeMode('light');
    if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
    else delete globalThis.document;
    if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
    else delete globalThis.window;
  });
  return {
    root, listeners,
    changeSystem(dark) {
      media.matches = dark;
      for (const listener of listeners) listener({ matches: dark });
    },
  };
}

test('system theme uses the current Windows color scheme', (t) => {
  const environment = themeEnvironment(t, true);
  assert.equal(applyThemeMode('system'), 'dark');
  assert.equal(environment.root.dataset.theme, 'dark');
  assert.equal(environment.root.style.colorScheme, 'dark');
  environment.changeSystem(false);
  assert.equal(environment.root.dataset.theme, 'light');
  assert.equal(environment.root.style.colorScheme, 'light');
  environment.changeSystem(true);
  assert.equal(environment.root.dataset.theme, 'dark');
});

test('system theme starts light when Windows uses light mode', (t) => {
  const environment = themeEnvironment(t);
  assert.equal(applyThemeMode('system'), 'light');
  environment.changeSystem(true);
  assert.equal(environment.root.dataset.theme, 'dark');
});

test('manual themes stop following Windows and repeated system selection does not duplicate listeners', (t) => {
  const environment = themeEnvironment(t);
  applyThemeMode('system');
  applyThemeMode('system');
  assert.equal(environment.listeners.size, 1);
  applyThemeMode('dark');
  assert.equal(environment.listeners.size, 0);
  environment.changeSystem(false);
  assert.equal(environment.root.dataset.theme, 'dark');
  applyThemeMode('light');
  environment.changeSystem(true);
  assert.equal(environment.root.dataset.theme, 'light');
});

test('system theme falls back to light when color scheme detection is unavailable', (t) => {
  const environment = themeEnvironment(t);
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  assert.equal(applyThemeMode('system'), 'light');
  assert.equal(environment.root.dataset.theme, 'light');
  assert.equal(environment.listeners.size, 0);
});

test('mergeSettings preserves the system theme preference', () => {
  assert.equal(mergeSettings({ theme_mode: 'system' }).theme_mode, 'system');
});

test('createDefaultSettings returns product defaults', () => {
  assert.deepEqual(createDefaultSettings(), {
    recording_enabled: true,
    max_history_items: 10000,
    retention_days: 30,
    global_shortcut: 'Ctrl+Shift+V',
    file_search_shortcut: 'Ctrl+Shift+F',
    autostart_enabled: false,
    preview_enabled: true,
    theme_mode: 'light',
    appearance: { theme: 'standard', transparency: 50, blur: 24, motion: true },
    auto_update_enabled: false,
    last_update_check_date: null,
    nav_filters_config: {
      visible: ['all', 'favorites', 'text', 'image', 'files'],
    },
    custom_data_dir: null,
    custom_log_dir: null,
    file_search: { everything_path: null, recent_dirs: [], sort: 'modified_desc', preview_enabled: true, compact_results: true },
  });
});

test('mergeSettings keeps defaults for missing backend values', () => {
  assert.deepEqual(mergeSettings({ recording_enabled: false }), {
    recording_enabled: false,
    max_history_items: 10000,
    retention_days: 30,
    global_shortcut: 'Ctrl+Shift+V',
    file_search_shortcut: 'Ctrl+Shift+F',
    autostart_enabled: false,
    preview_enabled: true,
    theme_mode: 'light',
    appearance: { theme: 'standard', transparency: 50, blur: 24, motion: true },
    auto_update_enabled: false,
    last_update_check_date: null,
    nav_filters_config: {
      visible: ['all', 'favorites', 'text', 'image', 'files'],
    },
    custom_data_dir: null,
    custom_log_dir: null,
    file_search: { everything_path: null, recent_dirs: [], sort: 'modified_desc', preview_enabled: true, compact_results: true },
  });
});

test('updateSettingValue updates one setting without mutating original', () => {
  const settings = createDefaultSettings();
  const next = updateSettingValue(settings, 'max_history_items', 50000);

  assert.equal(settings.max_history_items, 10000);
  assert.equal(next.max_history_items, 50000);
});

test('getErrorMessage preserves string errors returned by Tauri invoke', () => {
  assert.equal(getErrorMessage('copy is not implemented for image items', '复制失败'), 'copy is not implemented for image items');
});

test('getErrorMessage uses fallback for unknown errors', () => {
  assert.equal(getErrorMessage({ code: 'UNKNOWN' }, '复制失败'), '复制失败');
});

test('shouldClearHistory only allows explicit confirmation', () => {
  assert.equal(shouldClearHistory(true), true);
  assert.equal(shouldClearHistory(false), false);
});

test('formatShortcutFromEvent formats modifier combinations', () => {
  assert.equal(
    formatShortcutFromEvent({
      key: 'v',
      ctrlKey: true,
      altKey: true,
      shiftKey: false,
      metaKey: false,
    }),
    'Ctrl+Alt+V',
  );
});

test('validateShortcut requires a modifier and a main key', () => {
  assert.equal(validateShortcut('Ctrl+Shift+V'), true);
  assert.equal(validateShortcut('Ctrl+Shift'), false);
  assert.equal(validateShortcut('V'), false);
});

test('shortcut settings accept Alt+Space and a double Ctrl gesture', () => {
  assert.equal(formatShortcutFromEvent({key: ' ', altKey: true}), 'Alt+Space');
  assert.equal(validateShortcut('Alt+Space'), true);
  assert.equal(validateShortcut('Ctrl+Ctrl'), true);
  assert.equal(validateShortcut('Ctrl+Ctrl+V'), false);
  assert.equal(validateShortcut('Ctrl++V'), false);
});

test('updateSettingValue supports theme switching', () => {
  const settings = createDefaultSettings();
  const next = updateSettingValue(settings, 'theme_mode', 'dark');

  assert.equal(settings.theme_mode, 'light');
  assert.equal(next.theme_mode, 'dark');
});

test('mergeSettings preserves auto update values from backend', () => {
  assert.deepEqual(mergeSettings({
    auto_update_enabled: true,
    last_update_check_date: '2026-06-10',
  }), {
    recording_enabled: true,
    max_history_items: 10000,
    retention_days: 30,
    global_shortcut: 'Ctrl+Shift+V',
    file_search_shortcut: 'Ctrl+Shift+F',
    autostart_enabled: false,
    preview_enabled: true,
    theme_mode: 'light',
    appearance: { theme: 'standard', transparency: 50, blur: 24, motion: true },
    auto_update_enabled: true,
    last_update_check_date: '2026-06-10',
    nav_filters_config: {
      visible: ['all', 'favorites', 'text', 'image', 'files'],
    },
    custom_data_dir: null,
    custom_log_dir: null,
    file_search: { everything_path: null, recent_dirs: [], sort: 'modified_desc', preview_enabled: true, compact_results: true },
  });
});

test('shouldCheckForUpdatesToday only runs once per enabled day', () => {
  assert.equal(shouldCheckForUpdatesToday(false, null, '2026-06-10'), false);
  assert.equal(shouldCheckForUpdatesToday(true, '2026-06-10', '2026-06-10'), false);
  assert.equal(shouldCheckForUpdatesToday(true, '2026-06-09', '2026-06-10'), true);
  assert.equal(shouldCheckForUpdatesToday(true, null, '2026-06-10'), true);
});

test('toLocalDateString formats local date with zero padding', () => {
  assert.equal(toLocalDateString(new Date(2026, 5, 9)), '2026-06-09');
  assert.equal(toLocalDateString(new Date(2026, 0, 5)), '2026-01-05');
});
