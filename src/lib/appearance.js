export function defaultAppearance() {
  return { theme: 'standard', transparency: 50, blur: 24, motion: true };
}

export function normalizeAppearance(value) {
  const defaults = defaultAppearance();
  const bounded = (number, fallback, max) => typeof number === 'number' && Number.isFinite(number)
    ? Math.round(Math.min(max, Math.max(0, number))) : fallback;
  return {
    theme: value?.theme === 'glass' ? 'glass' : defaults.theme,
    transparency: bounded(value?.transparency, defaults.transparency, 90),
    blur: bounded(value?.blur, defaults.blur, 40),
    motion: typeof value?.motion === 'boolean' ? value.motion : defaults.motion,
  };
}

export function applyAppearance(value) {
  const appearance = normalizeAppearance(value);
  const root = document.documentElement;
  root.dataset.appearance = appearance.theme;
  root.style.setProperty('--glass-opacity', String((100 - appearance.transparency) / 100));
  root.style.setProperty('--glass-blur', `${appearance.blur}px`);
  root.dataset.motion = String(appearance.motion);
}
