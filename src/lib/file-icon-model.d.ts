export type FileIconKind = 'folder' | 'word' | 'spreadsheet' | 'presentation' | 'pdf' | 'text' | 'log' | 'markdown' | 'image' | 'audio' | 'video' | 'archive' | 'code' | 'data' | 'config' | 'script' | 'executable' | 'disk' | 'database' | 'font' | 'shortcut' | 'file';
export type FileIconDescriptor = {kind: FileIconKind; label: string; extension: string; badge: string};
export function fileIconDescriptor(file: {name?: string; extension?: string; isDirectory?: boolean}): FileIconDescriptor;
