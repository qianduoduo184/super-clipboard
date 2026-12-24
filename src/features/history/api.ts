import { invoke } from '@tauri-apps/api/core';
import type { EngineStatus, FilePreview, FileResult, FileSearchPage, FileSearchRequest, FileSearchSettings, PreviewRequest } from '../file-search/types';
import {
  mapBackendBackupInfo,
  type BackendBackupInfo,
  type BackupInfo,
} from '../../lib/backup-model';
import {
  mapBackendCapacityStatus,
  mapBackendItemDetailToViewItem,
  mapBackendItemToViewItem,
  type BackendClipboardCapacityStatus,
  type BackendClipboardItemDetail,
  type BackendClipboardItemSummary,
  type ClipboardCapacityStatus,
  type ViewClipboardItem,
  type ViewClipboardItemDetail,
} from '../../lib/clipboard-adapter';

export type ClipboardFilter = 'all' | 'favorites' | 'text' | 'html' | 'image' | 'files';

export type ClipboardSearchItem = BackendClipboardItemSummary;
export type ClipboardItemDetail = BackendClipboardItemDetail;

export type SearchFilters = {
  item_type?: string | null;
  favorites_only: boolean;
};

export type SearchCursor = {
  pinned: boolean;
  effective_rank: number;
  updated_at: number;
  id: string;
};

type BackendClipboardSearchPage = {
  items: ClipboardSearchItem[];
  next_cursor: SearchCursor | null;
};

export type ClipboardSearchPage = {
  items: ViewClipboardItem[];
  nextCursor: SearchCursor | null;
};

export type NavFiltersConfig = {
  visible: string[];
};

export type AppSettings = {
  recording_enabled: boolean;
  max_history_items: number;
  retention_days: number;
  global_shortcut: string;
  file_search_shortcut: string;
  autostart_enabled: boolean;
  preview_enabled: boolean;
  theme_mode: 'light' | 'dark' | 'system';
  appearance: import('../../lib/appearance').AppearanceSettings;
  auto_update_enabled: boolean;
  last_update_check_date: string | null;
  nav_filters_config: NavFiltersConfig;
  custom_data_dir?: string | null;
  custom_log_dir?: string | null;
  file_search?: FileSearchSettings;
  productivity?: import('../productivity/types').ProductivitySettings;
};

export type DiagnosticsInfo = {
  app_data_dir: string;
  log_path: string;
  clipboard_shortcut_active?: boolean;
  file_search_shortcut_active?: boolean;
  quarantined_cleanup_count?: number;
};

export type UpdateInfo = {
  available: boolean;
  version?: string | null;
  body?: string | null;
};

export function toSearchFilters(filter: ClipboardFilter): SearchFilters {
  return {
    item_type: filter === 'all' || filter === 'favorites' ? null : filter,
    favorites_only: filter === 'favorites',
  };
}

export async function searchItems(
  query: string,
  filter: ClipboardFilter,
  cursor?: SearchCursor | null,
  favoriteOnly = false,
): Promise<ClipboardSearchPage> {
  const page = await invoke<BackendClipboardSearchPage>('search_items', {
    query,
    filters: {...toSearchFilters(filter), ...(favoriteOnly ? {favorites_only: true} : {})},
    limit: 50,
    cursor: cursor ?? null,
  });
  return {
    items: page.items.map(mapBackendItemToViewItem),
    nextCursor: page.next_cursor,
  };
}

export async function getItemDetail(id: string): Promise<ViewClipboardItemDetail | null> {
  const item = await invoke<ClipboardItemDetail | null>('get_item_detail', { id });
  return item ? mapBackendItemDetailToViewItem(item) : null;
}

export async function copyItem(id: string, plainText?: boolean) {
  return invoke<void>('copy_item', { id, plainText: plainText ?? null });
}

export async function pasteItem(id: string, plainText?: boolean) {
  return invoke<void>('paste_item', { id, plainText: plainText ?? null });
}

export async function toggleFavorite(id: string) {
  return invoke<void>('toggle_favorite', { id });
}

export async function batchToggleFavorite(ids: string[], favorite: boolean) {
  return invoke<void>('batch_toggle_favorite', { ids, favorite });
}

export async function togglePin(id: string) {
  return invoke<void>('toggle_pin', { id });
}

export async function deleteItem(id: string) {
  return invoke<void>('delete_item', { id });
}

export async function batchDeleteItem(ids: string[]) {
  return invoke<void>('batch_delete_items', { ids });
}

export async function batchPasteItems(ids: string[], delimiter: string, plainText?: boolean) {
  return invoke<void>('batch_paste_items', { ids, delimiter, plainText: plainText ?? null });
}

export async function reorderItems(ids: string[]) {
  return invoke<void>('reorder_items', { ids });
}

export async function setRecordingEnabled(enabled: boolean) {
  return invoke<void>('set_recording_enabled', { enabled });
}

export async function getSettings() {
  return invoke<AppSettings>('get_settings');
}

export async function getClipboardStatus(): Promise<ClipboardCapacityStatus> {
  const status = await invoke<BackendClipboardCapacityStatus>('get_clipboard_status');
  return mapBackendCapacityStatus(status);
}

export async function updateSettings(nextSettings: AppSettings) {
  return invoke<AppSettings>('update_settings', { nextSettings });
}

export async function setGlobalShortcut(shortcut: string) {
  return invoke<AppSettings>('set_global_shortcut', { shortcut });
}

export async function setFileSearchShortcut(shortcut: string) {
  return invoke<AppSettings>('set_file_search_shortcut', { shortcut });
}

export async function setShortcutCapture(target: 'clipboard' | 'files' | null) {
  return invoke<void>('set_shortcut_capture', { target });
}

export async function clearHistory() {
  return invoke<void>('clear_history');
}

export async function getDiagnostics() {
  return invoke<DiagnosticsInfo>('get_diagnostics');
}

export async function checkForUpdates() {
  return invoke<UpdateInfo>('check_update');
}

export async function installUpdate() {
  return invoke<void>('install_update');
}

// 存储路径管理
export async function selectDirectory() {
  return invoke<string | null>('select_directory');
}

export async function migrateDirectory(oldPath: string, newPath: string, moveFiles: boolean) {
  return invoke<void>('migrate_directory', { oldPath, newPath, moveFiles });
}

export async function updateStorageSettings(customDataDir: string | null, customLogDir: string | null) {
  return invoke<AppSettings>('update_storage_settings', { customDataDir, customLogDir });
}

// 导入/导出备份
export type { BackupInfo } from '../../lib/backup-model';

export async function exportBackup() {
  return invoke<string>('export_backup');
}

export async function selectBackupFile() {
  return invoke<string | null>('select_backup_file');
}

export async function parseBackupInfo(backupPath: string) {
  const info = await invoke<BackendBackupInfo>('parse_backup_info', { backupPath });
  return mapBackendBackupInfo(info);
}

export async function importBackup(backupPath: string, merge: boolean) {
  return invoke<number>('import_backup', { backupPath, merge });
}

export const getFileSearchStatus = () => invoke<EngineStatus>('get_file_search_status');
export const startFileSearchEngine = () => invoke<void>('start_file_search_engine');
export const searchFiles = (request: FileSearchRequest) => invoke<FileSearchPage>('search_files', {request});
export const cancelFileSearch = (requestId?: number) => invoke<void>('cancel_file_search', {requestId});
export const getFileSearchDetail = (token: string) => invoke<FileResult>('get_file_search_detail', {token});
export const getFilePreview = (request: PreviewRequest) => invoke<FilePreview>('get_file_preview', {request});
export const openFileSearchResult = (token: string, operation: 'open' | 'reveal') => invoke<void>('open_file_search_result', {token, operation});
export const copyFileSearchPath = (token: string) => invoke<void>('copy_file_search_path', {token});
export const selectEverythingExecutable = () => invoke<string | null>('select_everything_executable');
export const openEverythingDownload = () => invoke<void>('open_everything_download');
export const updateFileSearchSettings = (options: FileSearchSettings) => invoke<FileSearchSettings>('update_file_search_settings', {options});

import type {FeatureDashboard,ItemMetadata,PasteQueue,SecurityStatus,SyncRequest,Tag,VaultEntry} from '../productivity/types';
export const getFeatureDashboard=(id:string|null)=>invoke<FeatureDashboard>('get_feature_dashboard',{id});
export const saveTag=(tag:Tag)=>invoke<void>('save_tag',{tag});
export const deleteTag=(id:string)=>invoke<void>('delete_tag',{id});
export const updateItemMetadata=(ids:string[],note:string|null,tags:string[]|null)=>invoke<void>('update_item_metadata',{ids,note,tags});
export const startPasteQueue=(ids:string[])=>invoke<PasteQueue>('start_paste_queue',{ids});
export const cancelPasteQueue=()=>invoke<void>('cancel_paste_queue');
export const pasteQueueNext=()=>invoke<PasteQueue>('paste_queue_next');
export const recognizeImage=(id:string,force=false)=>invoke<string>('recognize_image',{id,force});
export const editItemText=(id:string,expectedHash:string,text:string)=>invoke<void>('edit_item_text',{id,expectedHash,text});
export const startExternalEdit=(id:string)=>invoke<string>('start_external_edit',{id});
export const finishExternalEdit=(token:string,apply:boolean)=>invoke<void>('finish_external_edit',{token,apply});
export const createSticker=(id:string)=>invoke<void>('create_sticker',{id});
export const getSticker=()=>invoke<{id:string;text:string|null;image:string|null}>('get_sticker');
export const setStickerOptions=(opacity:number,passthrough:boolean)=>invoke<void>('set_sticker_options',{opacity,passthrough});
export const closeAuxiliaryWindow=()=>invoke<void>('close_auxiliary_window');
export const openFromDock=()=>invoke<void>('open_from_dock');
export const securityAction=(action:string,passphrase:string|null=null,id:string|null=null)=>invoke<SecurityStatus>('security_action',{action,passphrase,id});
export const vaultAction=(action:string,entry:VaultEntry|null=null,id:string|null=null)=>invoke<VaultEntry[]>('vault_action',{action,entry,id});
export const syncNow=(request:SyncRequest)=>invoke<{imported:number;deleted:number;skipped:number;failed:number}>('sync_now',{request});
export const retryBlobCleanup=()=>invoke<number>('retry_blob_cleanup');
export const createLanOffer=()=>invoke<{address:string;expires_seconds:number}>('create_lan_offer');
export const reclaimResources=()=>invoke<void>('reclaim_resources');
export const openContentUrl=(url:string)=>invoke<void>('open_content_url',{url});
export const showEdgeDock=()=>invoke<void>('show_edge_dock');
export const exportPortable=()=>invoke<string>('export_portable');
export const importTextMigration=()=>invoke<number>('import_text_migration');
