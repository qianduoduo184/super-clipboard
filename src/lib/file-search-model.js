import {workspaceRowHeight} from './workspace-model.js';

export const FILE_CATEGORIES = [
  {key: 'all', label: '全部'}, {key: 'folders', label: '文件夹'}, {key: 'word', label: 'Word'},
  {key: 'ppt', label: 'PPT'}, {key: 'excel', label: 'Excel'}, {key: 'pdf', label: 'PDF'},
  {key: 'txt', label: 'TXT'}, {key: 'images', label: '图片'}, {key: 'archives', label: '压缩文件'},
];
export function defaultFileSearchSettings() { return {everything_path: null, recent_dirs: [], sort: 'modified_desc', preview_enabled: true, compact_results: true}; }
export function fileRowHeight(compact) { return workspaceRowHeight(compact ? 'compact' : 'comfortable'); }
export function rememberDirectory(directories, path) { return [path, ...directories.filter(value => value.toLowerCase() !== path.toLowerCase())].slice(0, 10); }
export function currentFileResponse(expected, response) { return expected === response.requestId; }
export function filePageOffset(page, total, size = 50) { return (Math.min(Math.max(1, Math.trunc(Number(page)) || 1), Math.max(1, Math.ceil(total / size))) - 1) * size; }
export function fileSize(bytes) {
  if (bytes == null) return '未知';
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KiB', 'MiB', 'GiB', 'TiB']; let value = bytes / 1024; let unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++; }
  return `${value.toFixed(1)} ${units[unit]}`;
}
