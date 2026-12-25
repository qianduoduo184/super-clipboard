import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { ArrowLeft, Database, Download, Droplets, Eye, FileText, Filter, FolderOpen, HardDrive, Keyboard, Monitor, Moon, Power, Shield, Sparkles, Sun, Trash2, Upload, Waves } from 'lucide-react';
import {
  checkForUpdates,
  clearHistory,
  getDiagnostics,
  retryBlobCleanup,
  getSettings,
  installUpdate,
  setGlobalShortcut,
  setFileSearchShortcut,
  setShortcutCapture,
  getFileSearchStatus,
  selectEverythingExecutable,
  updateFileSearchSettings,
  updateSettings,
  selectDirectory,
  migrateDirectory,
  updateStorageSettings,
  exportBackup,
  selectBackupFile,
  parseBackupInfo,
  importBackup,
  type BackupInfo,
  type DiagnosticsInfo,
} from '../history/api';
import {
  applyThemeMode,
  createDefaultSettings,
  formatShortcutFromEvent,
  displayShortcut,
  mergeSettings,
  getErrorMessage,
  settingsStatusTone,
  shouldClearHistory,
  updateSettingValue,
  validateShortcut,
  type AppSettings,
} from '../../lib/settings-model';
import { getCurrentVersion } from '../../lib/version';
import { getBackupFormat } from '../../lib/backup-model';
import SettingsTip from '../../components/SettingsTip';
import {defaultFileSearchSettings} from '../../lib/file-search-model';
import {createShortcutRecorder} from '../../lib/shortcut-recorder';
import { applyAppearance, defaultAppearance, normalizeAppearance, type AppearanceSettings } from '../../lib/appearance';

function SettingsLabel({label, tip}: {label: string; tip: string}) {
  return <strong className="setting-label">{label}<SettingsTip label={label} text={tip} /></strong>;
}

type SettingsViewProps = {
  recording: boolean;
  onRecordingChange: (value: boolean) => void;
  onRecordingLoaded: (value: boolean) => void;
  onSettingsChanged: (settings: AppSettings) => void;
  onHistoryCleared: () => void;
  onBack: () => void;
};

export default function SettingsView({
  recording,
  onRecordingChange,
  onRecordingLoaded,
  onSettingsChanged,
  onHistoryCleared,
  onBack,
}: SettingsViewProps) {
  const [settings, setSettings] = useState<AppSettings>(() =>
    updateSettingValue(createDefaultSettings(), 'recording_enabled', recording),
  );
  const [status, setStatus] = useState('设置将在 Tauri 后端可用时自动同步');
  const [diagnostics, setDiagnostics] = useState<DiagnosticsInfo | null>(null);
  const [capturingShortcut, setCapturingShortcut] = useState<'clipboard' | 'files' | null>(null);
  const [shortcutDraft, setShortcutDraft] = useState('');
  const [shortcutError, setShortcutError] = useState('');
  const [captureReady, setCaptureReady] = useState(false);
  const shortcutRecorder = useRef(createShortcutRecorder());
  const [pendingDataDir, setPendingDataDir] = useState<string | null>(null);
  const [pendingLogDir, setPendingLogDir] = useState<string | null>(null);
  const [pendingBackup, setPendingBackup] = useState<{ path: string; info: BackupInfo } | null>(null);
  const [appVersion, setAppVersion] = useState<string>('');
  const [savingSettings, setSavingSettings] = useState(false);
  const [settingsSection, setSettingsSection] = useState('general');
  const savingRef = useRef(false);
  const [failedSettings, setFailedSettings] = useState<AppSettings | null>(null);
  const [everythingPathDraft, setEverythingPathDraft] = useState('');
  const [detectedEverythingPath, setDetectedEverythingPath] = useState<string | null>(null);
  const [choosingEverything, setChoosingEverything] = useState(false);
  const choosingEverythingRef = useRef(false);
  const [appearanceDraft, setAppearanceDraft] = useState(settings.appearance);

  useEffect(() => {
    setAppearanceDraft(settings.appearance);
    applyAppearance(settings.appearance);
  }, [settings.appearance]);

  function previewAppearance(patch: Partial<AppearanceSettings>) {
    const next = normalizeAppearance({...appearanceDraft, ...patch});
    setAppearanceDraft(next);
    applyAppearance(next);
  }

  function commitAppearance(patch: Partial<AppearanceSettings> = {}) {
    const next = normalizeAppearance({...appearanceDraft, ...patch});
    if (Object.keys(next).every(key => next[key as keyof AppearanceSettings] === settings.appearance[key as keyof AppearanceSettings])) return;
    void saveSettings({...settings, appearance: next});
  }

  useEffect(() => {
    shortcutRecorder.current.reset();
    setCaptureReady(false);
    if (!capturingShortcut) return;
    if (!isTauri()) { setCaptureReady(true); return; }
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const stop = await listen<{target: 'clipboard' | 'files'; shortcut: string}>('shortcut-captured', ({payload}) => {
          if (disposed || savingRef.current || payload.target !== capturingShortcut) return;
          setShortcutDraft(payload.shortcut);
          setShortcutError('');
        });
        if (disposed) { stop(); return; }
        unlisten = stop;
        await setShortcutCapture(capturingShortcut);
        if (!disposed) setCaptureReady(true);
      } catch (error) {
        if (!disposed) {
          setShortcutError(getErrorMessage(error, '快捷键录入未就绪，请重试'));
          setCapturingShortcut(null);
          setStatus('快捷键录入失败，请重试');
        }
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
      void setShortcutCapture(null).catch(() => {});
    };
  }, [capturingShortcut]);

  useEffect(() => {
    getCurrentVersion().then(setAppVersion).catch(() => setAppVersion('未知版本'));
  }, []);

  useEffect(() => {
    let ignore = false;
    getSettings()
      .then((backendSettings) => {
        if (ignore) return;
        const nextSettings = mergeSettings(backendSettings);
        setSettings(nextSettings);
        setEverythingPathDraft(nextSettings.file_search?.everything_path ?? '');
        applyThemeMode(nextSettings.theme_mode);
        onRecordingLoaded(nextSettings.recording_enabled);
        onSettingsChanged(nextSettings);
        setStatus('设置已从本地配置载入');
      })
      .catch(() => {
        if (ignore) return;
        setStatus('未连接 Tauri 后端，当前为本地预览设置');
      });

    getDiagnostics()
      .then((backendDiagnostics) => {
        if (ignore) return;
        setDiagnostics(backendDiagnostics);
      })
      .catch(() => {
        if (ignore) return;
        setDiagnostics(null);
      });

    getFileSearchStatus().then(engine => {if (!ignore) setDetectedEverythingPath(engine.exePath);}).catch(() => {});

    return () => {
      ignore = true;
    };
  }, [onRecordingLoaded]);

  async function saveSettings(nextSettings: AppSettings) {
    if (savingRef.current) return;
    if (!isTauri()) {
      setSettings(nextSettings);
      applyThemeMode(nextSettings.theme_mode);
      applyAppearance(nextSettings.appearance);
      onSettingsChanged(nextSettings);
      setStatus('仅在当前预览中生效；桌面应用会自动保存');
      return;
    }
    savingRef.current = true;
    setSavingSettings(true);
    setFailedSettings(null);
    setStatus('正在保存设置…');
    try {
      const savedSettings = await updateSettings(nextSettings);
      const mergedSettings = mergeSettings(savedSettings);
      setSettings(mergedSettings);
      applyThemeMode(mergedSettings.theme_mode);
      applyAppearance(mergedSettings.appearance);
      onRecordingLoaded(mergedSettings.recording_enabled);
      onSettingsChanged(mergedSettings);
      setStatus('设置已保存');
    } catch (error) {
      setFailedSettings(nextSettings);
      let recovery = '界面保留上次设置';
      try {
        const persisted = mergeSettings(await getSettings());
        setSettings(persisted);
        applyThemeMode(persisted.theme_mode);
        applyAppearance(persisted.appearance);
        onRecordingLoaded(persisted.recording_enabled);
        onSettingsChanged(persisted);
        recovery = '已恢复为本地保存的设置';
      } catch {
        setAppearanceDraft(settings.appearance);
        applyAppearance(settings.appearance);
      }
      setStatus(`保存失败：${getErrorMessage(error, '无法连接本地服务')}。${recovery}，可重试`);
    } finally {
      savingRef.current = false;
      setSavingSettings(false);
    }
  }

  async function saveEverythingPath(value: string | null) {
    if (savingRef.current) return;
    let path = value?.trim() ?? '';
    if (path.startsWith('"') && path.endsWith('"')) path = path.slice(1, -1).trim();
    savingRef.current = true;
    setSavingSettings(true);
    setStatus('正在保存 Everything 程序路径…');
    try {
      const latest = mergeSettings(await getSettings());
      const fileSearch = await updateFileSearchSettings({...defaultFileSearchSettings(), ...latest.file_search, everything_path: path || null});
      const next = {...latest, file_search: fileSearch};
      setSettings(next);
      setEverythingPathDraft(fileSearch.everything_path ?? '');
      onSettingsChanged(next);
      const engine = await getFileSearchStatus().catch(() => null);
      if (engine) setDetectedEverythingPath(engine.exePath);
      setStatus(fileSearch.everything_path ? 'Everything 程序路径已保存' : '已恢复自动检测 Everything 安装位置');
    } catch (error) {
      setEverythingPathDraft(settings.file_search?.everything_path ?? '');
      setStatus(`保存失败：${getErrorMessage(error, 'Everything 程序路径无法保存')}，已保留原配置`);
    } finally {
      savingRef.current = false;
      setSavingSettings(false);
    }
  }

  async function chooseEverythingPath() {
    if (savingRef.current || choosingEverythingRef.current) return;
    choosingEverythingRef.current = true;
    setChoosingEverything(true);
    try {
      const path = await selectEverythingExecutable();
      if (path) await saveEverythingPath(path);
    } catch (error) {
      setStatus(`无法选择 Everything 程序：${getErrorMessage(error, '文件选择器不可用')}`);
    } finally {
      choosingEverythingRef.current = false;
      setChoosingEverything(false);
    }
  }

  async function saveShortcut(shortcut: string, target = capturingShortcut ?? 'clipboard') {
    if (!validateShortcut(shortcut)) {
      setShortcutError('请按修饰键和主键的组合，或双击 Ctrl');
      return;
    }

    if (savingRef.current) return;
    savingRef.current = true;
    setSavingSettings(true);
    setShortcutError('');
    try {
      const savedSettings = await (target === 'files' ? setFileSearchShortcut(shortcut) : setGlobalShortcut(shortcut));
      void getDiagnostics().then(setDiagnostics).catch(() => {});
      const mergedSettings = mergeSettings(savedSettings);
      setSettings(mergedSettings);
      applyThemeMode(mergedSettings.theme_mode);
      onSettingsChanged(mergedSettings);
      setCapturingShortcut(null);
      setShortcutDraft('');
      setStatus(target === 'files' ? '文件搜索快捷键已更新' : '快捷键已更新');
    } catch (error) {
      setShortcutError(getErrorMessage(error, '快捷键无法注册'));
      setStatus('快捷键注册失败，已保留原快捷键');
    } finally {
      savingRef.current = false;
      setSavingSettings(false);
    }
  }

  function handleShortcutCapture(event: KeyboardEvent<HTMLDivElement>, target: 'clipboard' | 'files') {
    if (capturingShortcut !== target || savingRef.current) return;
    event.preventDefault();
    event.stopPropagation();
    if (!captureReady) return;

    const gesture = shortcutRecorder.current.record(event.nativeEvent, event.type as 'keydown' | 'keyup');
    if (event.type === 'keyup') {
      if (gesture) { setShortcutDraft(gesture); setShortcutError(''); }
      return;
    }
    if (event.repeat) return;

    if (event.key === 'Escape') {
      setCapturingShortcut(null);
      setShortcutDraft('');
      setShortcutError('');
      return;
    }

    if (event.key === 'Enter') {
      if (shortcutDraft) {
        void saveShortcut(shortcutDraft, target);
      }
      return;
    }

    const nextShortcut = formatShortcutFromEvent(event.nativeEvent);
    setShortcutDraft(nextShortcut);
    setShortcutError(nextShortcut && !validateShortcut(nextShortcut) ? '继续按下主键，或松开后再次按下 Ctrl' : '');
  }

  function cancelShortcutCapture() {
    setCapturingShortcut(null);
    setShortcutDraft('');
    setShortcutError('');
  }

  async function handleClearHistory() {
    if (!shouldClearHistory(window.confirm('确定要清空全部剪贴板历史和 blob 文件吗？'))) {
      return;
    }

    try {
      await clearHistory();
      onHistoryCleared();
      setStatus('历史记录已清空');
    } catch {
      setStatus('后端不可用，无法清空真实历史记录');
    }
  }

  async function handleManualUpdateCheck() {
    try {
      setStatus('正在检查更新...');
      const update = await checkForUpdates();
      if (!update.available) {
        const currentVersion = await getCurrentVersion();
        setStatus(`当前已是最新版本（${currentVersion}）`);
        window.alert(`当前已是最新版本（${currentVersion}）`);
        return;
      }
      const confirmed = window.confirm(`发现新版本 ${update.version ?? ''}，是否现在更新？`);
      if (confirmed) {
        setStatus('正在下载并安装更新...');
        await installUpdate();
        setStatus('更新已安装完成，应用即将重启');
        window.alert('更新已安装完成，应用将在 2 秒后自动重启');
      } else {
        setStatus('已取消更新');
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      let userMessage = '检查更新失败';

      if (message.includes('Could not fetch') || message.includes('404') || message.includes('Not Found')) {
        userMessage = '检查更新失败，GitHub Release 不存在或网络异常';
      } else if (message.includes('Network') || message.includes('timeout')) {
        userMessage = '检查更新失败，请检查网络连接';
      } else {
        userMessage = `检查更新失败: ${message}`;
      }

      setStatus(userMessage);
      window.alert(userMessage);
    }
  }

  function handleKeyboard(event: React.KeyboardEvent<HTMLElement>) {
    if (event.key === 'Escape') {
      event.preventDefault();
      if (capturingShortcut) {
        setCapturingShortcut(null);
        setShortcutDraft('');
        setShortcutError('');
      } else {
        onBack();
      }
    }
  }

  async function handleSelectDataDir() {
    try {
      const selected = await selectDirectory();
      if (selected) {
        setPendingDataDir(selected);
      }
    } catch (error) {
      setStatus(`选择目录失败: ${error}`);
    }
  }

  async function handleSelectLogDir() {
    try {
      const selected = await selectDirectory();
      if (selected) {
        setPendingLogDir(selected);
      }
    } catch (error) {
      setStatus(`选择目录失败: ${error}`);
    }
  }

  async function handleConfirmDataDirChange() {
    if (!pendingDataDir || !diagnostics) return;

    const oldPath = diagnostics.app_data_dir;
    const newPath = pendingDataDir;

    const choice = window.confirm(
      `即将更改数据目录：\n\n` +
      `当前目录: ${oldPath}\n` +
      `新目录: ${newPath}\n\n` +
      `是否将现有数据迁移到新目录？\n\n` +
      `[确定] = 迁移并切换\n` +
      `[取消] = 放弃更改`
    );

    if (!choice) {
      setPendingDataDir(null);
      setStatus('已取消数据目录更改');
      return;
    }

    try {
      setStatus('正在迁移数据...');
      await migrateDirectory(oldPath, newPath, true);

      const updatedSettings = await updateStorageSettings(newPath, settings.custom_log_dir ?? null);
      setSettings(mergeSettings(updatedSettings));
      onSettingsChanged(updatedSettings);

      setPendingDataDir(null);
      setStatus('数据目录已更改，需要重启应用生效');
      window.alert('数据目录已更改。请重启应用以应用新设置。');
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setStatus(`数据迁移失败: ${message}`);
      window.alert(`数据迁移失败: ${message}\n\n数据目录保持不变。`);
      setPendingDataDir(null);
    }
  }

  async function handleConfirmLogDirChange() {
    if (!pendingLogDir || !diagnostics) return;

    const oldPath = diagnostics.log_path.substring(0, diagnostics.log_path.lastIndexOf('\\'));
    const newPath = pendingLogDir;

    const choice = window.confirm(
      `即将更改日志目录：\n\n` +
      `当前目录: ${oldPath}\n` +
      `新目录: ${newPath}\n\n` +
      `是否将现有日志迁移到新目录？\n\n` +
      `[确定] = 迁移并切换\n` +
      `[取消] = 放弃更改`
    );

    if (!choice) {
      setPendingLogDir(null);
      setStatus('已取消日志目录更改');
      return;
    }

    try {
      setStatus('正在迁移日志...');
      await migrateDirectory(oldPath, newPath, true);

      const updatedSettings = await updateStorageSettings(settings.custom_data_dir ?? null, newPath);
      setSettings(mergeSettings(updatedSettings));
      onSettingsChanged(updatedSettings);

      setPendingLogDir(null);
      setStatus('日志目录已更改，需要重启应用生效');
      window.alert('日志目录已更改。请重启应用以应用新设置。');
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setStatus(`日志迁移失败: ${message}`);
      window.alert(`日志迁移失败: ${message}\n\n日志目录保持不变。`);
      setPendingLogDir(null);
    }
  }

  function handleCancelDataDirChange() {
    setPendingDataDir(null);
    setStatus('已取消数据目录更改');
  }

  function handleCancelLogDirChange() {
    setPendingLogDir(null);
    setStatus('已取消日志目录更改');
  }

  async function handleExportBackup() {
    try {
      setStatus('正在导出备份...');
      const savedPath = await exportBackup();
      setStatus(`备份已导出到: ${savedPath}`);
      window.alert(`备份导出成功！\n\n保存路径: ${savedPath}\n\n可以在文件管理器中打开该目录。`);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (message.includes('取消')) {
        setStatus('已取消导出');
      } else {
        setStatus(`导出失败: ${message}`);
        window.alert(`导出失败: ${message}`);
      }
    }
  }

  async function handleSelectBackupForImport() {
    try {
      const selected = await selectBackupFile();
      if (!selected) {
        setStatus('已取消导入');
        return;
      }

      setStatus('正在解析备份文件...');
      const info = await parseBackupInfo(selected);
      setPendingBackup({ path: selected, info });
      setStatus(`已选择${getBackupFormat(info)}备份: ${info.itemCount} 条记录`);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setStatus(`解析备份文件失败: ${message}`);
      window.alert(`解析备份文件失败: ${message}`);
    }
  }

  async function handleConfirmImport(merge: boolean) {
    if (!pendingBackup) return;

    const action = merge ? '合并' : '覆盖';
    const warning = merge
      ? '将导入备份数据并与现有数据合并（跳过重复项）。'
      : '将清空现有数据并导入备份（会自动创建临时备份）。';

    const confirmed = window.confirm(
      `即将${action}导入备份：\n\n` +
      `创建时间: ${new Date(pendingBackup.info.createdAt).toLocaleString()}\n` +
      `数据条数: ${pendingBackup.info.itemCount}\n` +
      `备份版本: ${pendingBackup.info.version}\n\n` +
      `${warning}\n\n` +
      `是否继续？`
    );

    if (!confirmed) {
      setStatus('已取消导入');
      return;
    }

    try {
      setStatus('正在导入备份...');
      const importedCount = await importBackup(pendingBackup.path, merge);

      setPendingBackup(null);
      setStatus(`导入成功，已导入 ${importedCount} 条记录`);
      window.alert(`导入成功！\n\n已导入 ${importedCount} 条记录。\n\n请刷新历史列表以查看导入的数据。`);

      // 触发历史记录刷新
      onHistoryCleared();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setStatus(`导入失败: ${message}`);
      window.alert(`导入失败: ${message}\n\n数据已回滚，请检查备份文件格式。`);
    }
  }

  function handleCancelImport() {
    setPendingBackup(null);
    setStatus('已取消导入');
  }

  return (
    <main className="app-shell settings-shell" onKeyDown={handleKeyboard}>
      <section className="toolbar">
        <div className="title-group">
          <button className="icon-button" title="返回" aria-label="返回上一页" onClick={onBack}>
            <ArrowLeft size={18} />
          </button>
          <div>
            <h1>设置</h1>
            <div className={`app-status settings-status ${settingsStatusTone(status)}`}>
              <span className="status-dot" aria-hidden="true" />
              <p role="status" aria-live="polite" title={status}>{status}</p>
            </div>
          </div>
        </div>
        {failedSettings && <button className="workspace-button" disabled={savingSettings} onClick={() => void saveSettings(failedSettings)}>重试保存</button>}
      </section>

      <nav className="settings-navigation" aria-label="设置分组">{[{id: 'general', label: '常规'}, {id: 'appearance', label: '外观'}, {id: 'history', label: '记录规则'}, {id: 'shortcuts', label: '快捷键'}, {id: 'storage', label: '备份与存储'}, {id: 'about', label: '诊断与关于'}].map(group => <button key={group.id} className={settingsSection === group.id ? 'active' : ''} aria-pressed={settingsSection === group.id} aria-controls={`settings-${group.id}-title`} onClick={() => {setCapturingShortcut(null); setShortcutDraft(''); setShortcutError(''); setSettingsSection(group.id); document.querySelector('.settings-list')?.scrollTo(0, 0);}}>{group.label}</button>)}</nav>
      <fieldset className="settings-list" disabled={savingSettings || choosingEverything} aria-busy={savingSettings || choosingEverything}>
<section className="settings-section" hidden={settingsSection !== 'general'} aria-labelledby="settings-general-title"><h2 id="settings-general-title" className="settings-section-title">常规</h2>
<div className="setting-row theme-setting">
          <span className="setting-icon"><Sun size={18} /></span>
          <span>
            <SettingsLabel label="主题" tip="选择亮色、暗色，或随 Windows 系统主题自动切换" />
          </span>
          <div className="segmented-control theme-selector" role="group" aria-label="主题模式">
            <button
              className={settings.theme_mode === 'light' ? 'active' : ''}
              aria-pressed={settings.theme_mode === 'light'}
              onClick={() => void saveSettings(updateSettingValue(settings, 'theme_mode', 'light'))}
            >
              <Sun size={15} />
              亮色
            </button>
            <button
              className={settings.theme_mode === 'dark' ? 'active' : ''}
              aria-pressed={settings.theme_mode === 'dark'}
              onClick={() => void saveSettings(updateSettingValue(settings, 'theme_mode', 'dark'))}
            >
              <Moon size={15} />
              暗色
            </button>
            <button
              className={settings.theme_mode === 'system' ? 'active' : ''}
              aria-pressed={settings.theme_mode === 'system'}
              onClick={() => void saveSettings(updateSettingValue(settings, 'theme_mode', 'system'))}
            >
              <Monitor size={15} />
              跟随系统
            </button>
          </div>
        </div>
<label className="setting-row">
          <span className="setting-icon"><Eye size={18} /></span>
          <span>
            <SettingsLabel label="详情预览" tip="关闭后主界面只显示历史列表" />
          </span>
          <input
            type="checkbox"
            checked={settings.preview_enabled}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'preview_enabled', event.target.checked))
            }
          />
        </label>
<label className="setting-row">
          <span className="setting-icon"><Power size={18} /></span>
          <span>
            <SettingsLabel label="开机启动" tip="登录 Windows 后自动启动后台监听" />
          </span>
          <input
            type="checkbox"
            checked={settings.autostart_enabled}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'autostart_enabled', event.target.checked))
            }
          />
        </label>
<div className="setting-row everything-path-setting">
          <span className="setting-icon"><FolderOpen size={18} /></span>
          <span>
            <SettingsLabel label="Everything 程序" tip="指定本机 Everything.exe 的完整路径，支持不同安装目录或便携版。选择后保存，也可手动输入并保存；自动检测会清除自定义路径。" />
            <input className="everything-path-input" aria-label="Everything 程序路径" title={everythingPathDraft || detectedEverythingPath || '自动检测安装位置'} placeholder={detectedEverythingPath || '自动检测安装位置'} value={everythingPathDraft} onChange={event => setEverythingPathDraft(event.target.value)} onKeyDown={event => {if (event.key === 'Enter') {event.preventDefault(); event.stopPropagation(); void saveEverythingPath(everythingPathDraft);}}} />
          </span>
          <div className="everything-path-actions">
            <button aria-label="选择 Everything 程序" onClick={() => void chooseEverythingPath()}>选择</button>
            <button aria-label="保存 Everything 路径" onClick={() => void saveEverythingPath(everythingPathDraft)}>保存</button>
            <button aria-label="自动检测 Everything" onClick={() => void saveEverythingPath(null)}>自动检测</button>
          </div>
        </div>
</section>
<section className="settings-section appearance-section" hidden={settingsSection !== 'appearance'} aria-labelledby="settings-appearance-title">
  <div className="appearance-heading"><h2 id="settings-appearance-title" className="settings-section-title">外观</h2>{settings.appearance.theme === 'glass' && <button className="appearance-reset" onClick={() => commitAppearance({...defaultAppearance(), theme: 'glass'})}>恢复默认</button>}</div>
  <div className="setting-row">
    <span className="setting-icon"><Sparkles size={18} /></span>
    <span><strong>外观主题</strong><small>液态玻璃是独立主题；亮暗模式在「常规」中选择。</small></span>
    <div className="segmented-control" role="group" aria-label="外观主题">
      {([{value: 'standard', label: '标准主题'}, {value: 'glass', label: '液态玻璃'}] as const).map(theme => <button key={theme.value} className={settings.appearance.theme === theme.value ? 'active' : ''} aria-pressed={settings.appearance.theme === theme.value} onClick={() => void saveSettings({...settings, appearance: {...settings.appearance, theme: theme.value}})}>{theme.label}</button>)}
    </div>
  </div>
  {settings.appearance.theme === 'glass' && <>
  <div className="glass-preview" aria-label="液态玻璃效果预览">
    <div className="glass-preview-card"><span className="glass-preview-icon"><Sparkles size={20} /></span><div><strong>轻盈，清晰，触手可及。</strong><p>Liquid Glass · 液态玻璃</p></div><span className="glass-preview-chip">Aa</span></div>
    <span className="glass-preview-caption">拖动滑块，即时预览</span>
  </div>
  {([{key: 'transparency', label: '透明度', max: 90, unit: '%', icon: <Droplets size={18} />, tip: '默认 50%。0% 为不透明，最高 90%；文字和图标始终保持清晰。松开滑块后自动保存。'}, {key: 'blur', label: '背景模糊', max: 40, unit: 'px', icon: <Waves size={18} />, tip: '默认 24px，可调 0–40px。0 关闭模糊；Windows 桌面背景使用系统模糊，滑块调节界面玻璃模糊。'}] as const).map(control => <div className="setting-row glass-setting" key={control.key}>
    <span className="setting-icon">{control.icon}</span><span><SettingsLabel label={control.label} tip={control.tip} /></span>
    <div className="glass-slider-control"><input type="range" aria-label={control.label} min={0} max={control.max} step={1} value={appearanceDraft[control.key]} onChange={event => previewAppearance({[control.key]: Number(event.target.value)})} onPointerUp={event => commitAppearance({[control.key]: Number(event.currentTarget.value)})} onKeyUp={event => {if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown'].includes(event.key)) commitAppearance({[control.key]: Number(event.currentTarget.value)});}} onBlur={event => commitAppearance({[control.key]: Number(event.currentTarget.value)})} /><output>{appearanceDraft[control.key]}{control.unit}</output></div>
  </div>)}
  <label className="setting-row glass-setting"><span className="setting-icon"><Sparkles size={18} /></span><span><SettingsLabel label="界面动效" tip="轻柔的进入、切换和按压反馈。系统启用减少动态效果时，自动关闭动画。" /></span><input type="checkbox" checked={appearanceDraft.motion} onChange={event => commitAppearance({motion: event.target.checked})} /></label>
  </>}
</section>
<section className="settings-section" hidden={settingsSection !== 'history'} aria-labelledby="settings-history-title"><h2 id="settings-history-title" className="settings-section-title">记录规则</h2>
<label className="setting-row">
          <span className="setting-icon"><Power size={18} /></span>
          <span>
            <SettingsLabel label="记录剪贴板" tip="关闭后不会写入新的历史记录" />
          </span>
          <input
            type="checkbox"
            checked={settings.recording_enabled}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'recording_enabled', event.target.checked))
            }
          />
        </label>
<label className="setting-row">
          <span className="setting-icon"><Database size={18} /></span>
          <span>
            <SettingsLabel label="最大历史条数" tip="超过限制后自动清理非收藏记录" />
          </span>
          <select
            value={settings.max_history_items}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'max_history_items', Number(event.target.value)))
            }
          >
            <option value="1000">1,000</option>
            <option value="5000">5,000</option>
            <option value="10000">10,000</option>
            <option value="50000">50,000</option>
          </select>
        </label>
<label className="setting-row">
          <span className="setting-icon"><Shield size={18} /></span>
          <span>
            <SettingsLabel label="最长保存时间" tip="默认记录全部内容，按保留时间清理" />
          </span>
          <select
            value={settings.retention_days}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'retention_days', Number(event.target.value)))
            }
          >
            <option value="7">7 天</option>
            <option value="14">14 天</option>
            <option value="30">30 天</option>
            <option value="0">永久</option>
          </select>
        </label>
<div className="setting-row danger-setting">
          <span className="setting-icon"><Trash2 size={18} /></span>
          <span>
            <SettingsLabel label="清空历史" tip="删除历史记录和未引用 blob 文件" />
          </span>
          <button className="danger-button" onClick={() => void handleClearHistory()}>
            清空
          </button>
        </div>
</section>
<section className="settings-section" hidden={settingsSection !== 'shortcuts'} aria-labelledby="settings-shortcuts-title"><h2 id="settings-shortcuts-title" className="settings-section-title">快捷键</h2>
        {diagnostics?.clipboard_shortcut_active === false && <p className="setting-validation-error" role="alert">剪贴板快捷键未启用，可能已被其他程序占用。请修改快捷键并保存；双击 Ctrl 需要原生键盘监听正常运行。</p>}
        {diagnostics?.file_search_shortcut_active === false && <p className="setting-validation-error" role="alert">文件搜索快捷键未启用，可能已被其他程序占用。请修改快捷键并保存。</p>}
<div className="setting-row shortcut-setting">
          <span className="setting-icon"><Keyboard size={18} /></span>
          <span>
            <SettingsLabel label="全局快捷键" tip="打开剪贴板历史面板；支持 Alt+Space 或 Ctrl 双击。两次短按 Ctrl 需在 400 毫秒内完成；Enter 保存，Esc 取消" />
            {shortcutError && capturingShortcut === 'clipboard' && <small className="setting-validation-error" role="alert">{shortcutError}</small>}
          </span>
          <div
            className={capturingShortcut === 'clipboard' ? 'shortcut-capture capturing' : 'shortcut-capture'}
            tabIndex={0}
            data-ready={captureReady}
            onKeyDown={event => handleShortcutCapture(event, 'clipboard')}
            onKeyUp={event => handleShortcutCapture(event, 'clipboard')}
            onBlur={event => {if (capturingShortcut === 'clipboard' && !event.currentTarget.contains(event.relatedTarget)) cancelShortcutCapture();}}
          >
            <span>{capturingShortcut === 'clipboard' && !captureReady ? '准备录入…' : displayShortcut(capturingShortcut === 'clipboard' ? shortcutDraft || settings.global_shortcut : settings.global_shortcut)}</span>
            {capturingShortcut === 'clipboard' ? (
              <button onClick={() => void saveShortcut(shortcutDraft)} disabled={!captureReady || !validateShortcut(shortcutDraft)}>
                保存
              </button>
            ) : (
              <button
                onClick={(event) => {
                  setCapturingShortcut('clipboard');
                  setShortcutDraft('');
                  setShortcutError('');
                  event.currentTarget.parentElement?.focus();
                }}
              >
                修改
              </button>
            )}
          </div>
        </div>
<div className="setting-row shortcut-setting">
          <span className="setting-icon"><Keyboard size={18} /></span>
          <span>
            <SettingsLabel label="文件搜索快捷键" tip="在任意应用中打开文件搜索；支持 Alt+Space 或 Ctrl 双击，需与剪贴板不同。两次短按 Ctrl 需在 400 毫秒内完成；Enter 保存，Esc 取消" />
            {shortcutError && capturingShortcut === 'files' && <small className="setting-validation-error" role="alert">{shortcutError}</small>}
          </span>
          <div className={capturingShortcut === 'files' ? 'shortcut-capture capturing' : 'shortcut-capture'} tabIndex={0} data-ready={captureReady} onKeyDown={event => handleShortcutCapture(event, 'files')} onKeyUp={event => handleShortcutCapture(event, 'files')} onBlur={event => {if (capturingShortcut === 'files' && !event.currentTarget.contains(event.relatedTarget)) cancelShortcutCapture();}}>
            <span>{capturingShortcut === 'files' && !captureReady ? '准备录入…' : displayShortcut(capturingShortcut === 'files' ? shortcutDraft || settings.file_search_shortcut : settings.file_search_shortcut)}</span>
            {capturingShortcut === 'files' ? <button aria-label="保存文件搜索快捷键" disabled={!captureReady || !validateShortcut(shortcutDraft)} onClick={() => void saveShortcut(shortcutDraft, 'files')}>保存</button> : <button aria-label="修改文件搜索快捷键" onClick={event => {setCapturingShortcut('files'); setShortcutDraft(''); setShortcutError(''); event.currentTarget.parentElement?.focus();}}>修改</button>}
          </div>
        </div>
<div className="setting-row shortcut-help">
          <span className="setting-icon"><Keyboard size={18} /></span>
          <span>
            <SettingsLabel label="选择并粘贴" tip="在历史列表中选择条目后按下" />
          </span>
          <div className="shortcut-display">
            <kbd>Enter</kbd>
          </div>
        </div>
<div className="setting-row shortcut-help">
          <span className="setting-icon"><Keyboard size={18} /></span>
          <span>
            <SettingsLabel label="隐藏窗口" tip="关闭剪贴板面板返回工作区" />
          </span>
          <div className="shortcut-display">
            <kbd>ESC</kbd>
          </div>
        </div>
<div className="setting-row shortcut-help">
          <span className="setting-icon"><Keyboard size={18} /></span>
          <span>
            <SettingsLabel label="上下导航" tip="在历史列表中移动选择" />
          </span>
          <div className="shortcut-display">
            <kbd>↑</kbd>
            <kbd>↓</kbd>
          </div>
        </div>
</section>
<section className="settings-section" hidden={settingsSection !== 'storage'} aria-labelledby="settings-storage-title"><h2 id="settings-storage-title" className="settings-section-title">备份与存储</h2>
<div className="setting-row">
          <span className="setting-icon"><Download size={18} /></span>
          <span>
            <SettingsLabel label="导出备份" tip="将剪贴板历史和图片流式导出为 ZIP 备份" />
          </span>
          <button onClick={handleExportBackup}>
            <Download size={14} style={{ marginRight: '4px' }} />
            导出
          </button>
        </div>
<div className="setting-row">
          <span className="setting-icon"><Upload size={18} /></span>
          <span>
            <SettingsLabel label="导入备份" tip="从 ZIP 备份或旧版 JSON 备份恢复剪贴板历史" />
            {pendingBackup && <small>{`${getBackupFormat(pendingBackup.info)} · ${pendingBackup.info.itemCount} 条记录 (${new Date(pendingBackup.info.createdAt).toLocaleDateString()})`}</small>}
          </span>
          <div style={{ display: 'flex', gap: '6px' }}>
            {pendingBackup ? (
              <>
                <button onClick={() => handleConfirmImport(true)}>合并</button>
                <button onClick={() => handleConfirmImport(false)}>覆盖</button>
                <button onClick={handleCancelImport}>取消</button>
              </>
            ) : (
              <button onClick={handleSelectBackupForImport}>
                <Upload size={14} style={{ marginRight: '4px' }} />
                选择
              </button>
            )}
          </div>
        </div>
<div className="setting-row">
          <span className="setting-icon"><Database size={18} /></span>
          <span>
            <strong>数据目录</strong>
            <small title={pendingDataDir || settings.custom_data_dir || diagnostics?.app_data_dir || '默认路径'}>
              {pendingDataDir || settings.custom_data_dir || diagnostics?.app_data_dir || '默认路径'}
            </small>
          </span>
          <div style={{ display: 'flex', gap: '6px' }}>
            {pendingDataDir ? (
              <>
                <button onClick={handleConfirmDataDirChange}>确认</button>
                <button onClick={handleCancelDataDirChange}>取消</button>
              </>
            ) : (
              <button onClick={handleSelectDataDir}>
                <FolderOpen size={14} style={{ marginRight: '4px' }} />
                更改
              </button>
            )}
          </div>
        </div>
<div className="setting-row">
          <span className="setting-icon"><FileText size={18} /></span>
          <span>
            <strong>日志目录</strong>
            <small title={pendingLogDir || settings.custom_log_dir || (diagnostics?.log_path ? diagnostics.log_path.substring(0, diagnostics.log_path.lastIndexOf('\\')) : '默认路径')}>
              {pendingLogDir || settings.custom_log_dir || (diagnostics?.log_path ? diagnostics.log_path.substring(0, diagnostics.log_path.lastIndexOf('\\')) : '默认路径')}
            </small>
          </span>
          <div style={{ display: 'flex', gap: '6px' }}>
            {pendingLogDir ? (
              <>
                <button onClick={handleConfirmLogDirChange}>确认</button>
                <button onClick={handleCancelLogDirChange}>取消</button>
              </>
            ) : (
              <button onClick={handleSelectLogDir}>
                <FolderOpen size={14} style={{ marginRight: '4px' }} />
                更改
              </button>
            )}
          </div>
        </div>
</section>
<section className="settings-section" hidden={settingsSection !== 'about'} aria-labelledby="settings-about-title"><h2 id="settings-about-title" className="settings-section-title">诊断与关于</h2>
<div className="setting-row"><span className="setting-icon"><Shield size={18}/></span><span><strong>已隔离的清理项</strong><small>异常项不会阻断启动或删除目录外文件；修正文件权限后可重试。</small></span><button onClick={() => void retryBlobCleanup().then(async count => {setStatus(count ? `仍有 ${count} 个清理项被隔离，请检查日志与文件权限` : '清理重试完成'); setDiagnostics(await getDiagnostics());}).catch(error => setStatus(`清理重试失败：${getErrorMessage(error, '请稍后重试')}`))}>重试（{diagnostics?.quarantined_cleanup_count??0}）</button></div>
<div className="setting-row">
          <span className="setting-icon"><FileText size={18} /></span>
          <span>
            <strong>运行日志</strong>
            <small title={diagnostics?.log_path ?? undefined}>{diagnostics?.log_path ?? 'Tauri 后端可用后显示日志路径'}</small>
          </span>
        </div>
<div className="setting-row">
          <span className="setting-icon"><Database size={18} /></span>
          <span>
            <strong>数据目录</strong>
            <small title={diagnostics?.app_data_dir ?? undefined}>{diagnostics?.app_data_dir ?? 'Tauri 后端可用后显示数据目录'}</small>
          </span>
        </div>
<div className="setting-row">
          <span className="setting-icon"><Shield size={18} /></span>
          <span>
            <strong>版本</strong>
            <small>{appVersion || '加载中...'} · MIT License</small>
          </span>
        </div>
<label className="setting-row">
          <span className="setting-icon"><Download size={18} /></span>
          <span>
            <SettingsLabel label="自动检查更新" tip="每天第一次启动时检查 GitHub Release 更新" />
          </span>
          <input
            type="checkbox"
            checked={settings.auto_update_enabled}
            onChange={(event) =>
              void saveSettings(updateSettingValue(settings, 'auto_update_enabled', event.target.checked))
            }
          />
        </label>
<div className="setting-row">
          <span className="setting-icon"><Download size={18} /></span>
          <span>
            <SettingsLabel label="手动检查更新" tip="发现新版本后确认再下载并安装" />
          </span>
          <button onClick={() => void handleManualUpdateCheck()}>
            检查
          </button>
        </div>
</section>
      </fieldset>
    </main>
  );
}
