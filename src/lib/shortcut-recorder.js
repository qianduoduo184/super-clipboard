export function createShortcutRecorder() {
  let down = null;
  let previousUp = null;
  const pressed = new Set();
  const clearTaps = () => { down = null; previousUp = null; };
  return {
    reset() { clearTaps(); pressed.clear(); },
    record(event, type) {
      const code = event.code || event.key;
      const isCtrl = event.key === 'Control';
      if (type === 'keydown') {
        if (event.repeat || pressed.has(code)) return null;
        pressed.add(code);
        if (isCtrl && pressed.size === 1 && !event.altKey && !event.shiftKey && !event.metaKey) {
          down = {code, time: event.timeStamp};
        } else {
          clearTaps();
        }
        return null;
      }
      pressed.delete(code);
      if (!isCtrl) return null;
      const tap = down;
      down = null;
      if (!tap || tap.code !== code || pressed.size || event.timeStamp - tap.time > 250) {
        previousUp = null;
        return null;
      }
      if (previousUp !== null && event.timeStamp - previousUp <= 400) {
        previousUp = null;
        return 'Ctrl+Ctrl';
      }
      previousUp = event.timeStamp;
      return null;
    },
  };
}
