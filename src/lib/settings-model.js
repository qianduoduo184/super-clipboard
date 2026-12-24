import { defaultAppearance, normalizeAppearance } from './appearance.js';

let removeSystemThemeListener;

export function createDefaultSettings() {
  return {
    recording_enabled: true,
    max_history_items: 10000,
    retention_days: 30,
    global_shortcut: 'Ctrl+Shift+V',
    file_search_shortcut: 'Ctrl+Shift+F',
    autostart_enabled: false,
    preview_enabled: true,
    theme_mode: 'light',
    appearance: defaultAppearance(),
    auto_update_enabled: false,
    last_update_check_date: null,
    nav_filters_config: {
      visible: ['all', 'favorites', 'text', 'image', 'files'],
    },
    custom_data_dir: null,
    custom_log_dir: null,
    file_search: { everything_path: null, recent_dirs: [], sort: 'modified_desc', preview_enabled: true, compact_results: true },
  };
}

export function mergeSettings(settings) {
  return {
    ...createDefaultSettings(),
    ...settings,
    appearance: normalizeAppearance(settings?.appearance),
  };
}

export function applyThemeMode(themeMode) {
  removeSystemThemeListener?.();
  removeSystemThemeListener = undefined;
  const media = themeMode === 'system' && typeof window !== 'undefined' && typeof window.matchMedia === 'function'
    ? window.matchMedia('(prefers-color-scheme: dark)')
    : null;
  const updateTheme = () => {
    const resolvedTheme = themeMode === 'dark' || (themeMode === 'system' && media?.matches) ? 'dark' : 'light';
    document.documentElement.dataset.theme = resolvedTheme;
    document.documentElement.style.colorScheme = resolvedTheme;
    return resolvedTheme;
  };
  const resolvedTheme = updateTheme();
  if (media) {
    media.addEventListener('change', updateTheme);
    removeSystemThemeListener = () => media.removeEventListener('change', updateTheme);
  }
  return resolvedTheme;
}

export function formatShortcutFromEvent(event) {
  const parts = [];
  if (event.ctrlKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  if (event.metaKey) parts.push('Meta');

  const key = normalizeShortcutKey(event.key);
  if (key && !['Ctrl', 'Alt', 'Shift', 'Meta'].includes(key)) {
    parts.push(key);
  }

  return parts.join('+');
}

export function validateShortcut(shortcut) {
  if (shortcut === 'Ctrl+Ctrl') return true;
  const parts = shortcut.split('+').map((part) => part.trim());
  const modifiers = ['Ctrl', 'Alt', 'Shift', 'Meta'];
  const keys = parts.filter((part) => !modifiers.includes(part));
  return parts.every(Boolean) && new Set(parts).size === parts.length
    && parts.some((part) => modifiers.includes(part)) && keys.length === 1;
}

export function displayShortcut(shortcut) {
  return shortcut === 'Ctrl+Ctrl' ? 'Ctrl 双击' : shortcut;
}

function normalizeShortcutKey(key) {
  if (!key) return '';
  if (key === 'Control') return 'Ctrl';
  if (key === 'Alt') return 'Alt';
  if (key === 'Shift') return 'Shift';
  if (key === 'Meta') return 'Meta';
  if (key === ' ') return 'Space';
  if (key.length === 1) return key.toUpperCase();
  return key.length > 1 ? key[0].toUpperCase() + key.slice(1) : key;
}

export function updateSettingValue(settings, key, value) {
  return {
    ...settings,
    [key]: value,
  };
}

export function getErrorMessage(error, fallback) {
  if (typeof error === 'string' && error.trim().length > 0) {
    return error;
  }
  if (error instanceof Error && error.message.trim().length > 0) {
    return error.message;
  }
  return fallback;
}

export function settingsStatusTone(message) {
  if (/失败|无法|错误|异常/.test(message)) return 'error';
  if (/未连接|后端不可用|仅.*生效/.test(message)) return 'warning';
  if (/正在|将在/.test(message)) return 'pending';
  if (/已保存|已更新|载入|成功|已导出|已更改|已清空|最新版本|已安装|已恢复自动检测/.test(message)) return 'success';
  return 'neutral';
}

export function shouldClearHistory(confirmed) {
  return confirmed === true;
}

export function shouldCheckForUpdatesToday(enabled, lastCheckDate, today) {
  return enabled === true && lastCheckDate !== today;
}

export function toLocalDateString(date) {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}
