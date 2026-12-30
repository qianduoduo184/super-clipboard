import {invoke} from '@tauri-apps/api/core';

export const hideMainWindow = () => invoke<number>('hide_main_window');
export const showMainWindow = (expectedRevision?: number) => invoke<void>('show_main_window', {expectedRevision});
