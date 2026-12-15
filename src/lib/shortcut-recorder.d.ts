type RecordedKeyEvent = Pick<KeyboardEvent, 'key' | 'code' | 'timeStamp' | 'repeat' | 'altKey' | 'shiftKey' | 'metaKey'>;
export function createShortcutRecorder(): {
  reset(): void;
  record(event: RecordedKeyEvent, type: 'keydown' | 'keyup'): 'Ctrl+Ctrl' | null;
};
