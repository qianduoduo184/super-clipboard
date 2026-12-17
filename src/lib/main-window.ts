import {invoke} from '@tauri-apps/api/core';

export const hideMainWindow = () => invoke<void>('hide_main_window');
export const showMainWindow = () => invoke<void>('show_main_window');
