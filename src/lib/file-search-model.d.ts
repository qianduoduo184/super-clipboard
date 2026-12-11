import type {FileCategory, FileSearchSettings} from '../features/file-search/types';
export const FILE_CATEGORIES: {key: FileCategory; label: string}[];
export function defaultFileSearchSettings(): FileSearchSettings;
export function fileRowHeight(compact: boolean): number;
export function rememberDirectory(directories: string[], path: string): string[];
export function currentFileResponse(expected: number, response: {requestId: number}): boolean;
export function filePageOffset(page: unknown, total: number, size?: number): number;
export function fileSize(bytes: number | null): string;
