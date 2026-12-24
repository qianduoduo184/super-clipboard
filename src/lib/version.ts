import { getVersion } from '@tauri-apps/api/app';

let cachedVersion: string | null = null;

export async function getCurrentVersion(): Promise<string> {
  if (cachedVersion) {
    return cachedVersion;
  }

  let rawVersion: string;
  try {
    rawVersion = await getVersion();
  } catch (error) {
    console.warn('Failed to get native app version; using bundled version:', error);
    rawVersion = import.meta.env.VITE_APP_VERSION;
  }
  // Format: "1.0.3+5" -> "v1.0.3 build 5".
  const match = rawVersion.match(/^(\d+\.\d+\.\d+)\+(\d+)$/);
  cachedVersion = match ? `v${match[1]} build ${match[2]}` : `v${rawVersion}`;
  return cachedVersion;
}
