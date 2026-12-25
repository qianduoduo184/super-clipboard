export type AppearanceSettings = { theme: 'standard' | 'glass'; transparency: number; blur: number; motion: boolean };
export function defaultAppearance(): AppearanceSettings;
export function normalizeAppearance(value?: Partial<AppearanceSettings> | null): AppearanceSettings;
export function applyAppearance(value?: Partial<AppearanceSettings> | null): void;
