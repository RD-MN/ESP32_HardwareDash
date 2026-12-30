import type { UiCorners, UiDensity, UiSettings, UiTheme } from '../types';

export const UI_STORAGE_KEY = 'esp32_hwm_ui_v1';

export const UI_THEMES: { id: UiTheme; label: string }[] = [
  { id: 'slate_dark', label: 'Slate Dark' },
  { id: 'clean_light', label: 'Clean Light' },
  { id: 'obsidian_gold', label: 'Obsidian Gold' },
  { id: 'nord_graphite', label: 'Nord Graphite' },
  { id: 'high_contrast', label: 'High Contrast' },
];

export const UI_CORNERS: { id: UiCorners; label: string }[] = [
  { id: 'sharp', label: 'Sharp' },
  { id: 'rounded', label: 'Rounded' },
  { id: 'soft', label: 'Soft' },
];

export const DEFAULT_UI: UiSettings = {
  theme: 'slate_dark',
  density: 'comfortable',
  bg_scrim: 75,
  bg_rev: 0,
  corners: 'rounded',
  card_opacity: 100,
};

export function isValidUiTheme(v: unknown): v is UiTheme {
  return UI_THEMES.some((t) => t.id === v);
}

export function isValidUiDensity(v: unknown): v is UiDensity {
  return v === 'comfortable' || v === 'compact';
}

export function isValidUiCorners(v: unknown): v is UiCorners {
  return UI_CORNERS.some((c) => c.id === v);
}

export function clampScrim(v: number): number {
  if (!Number.isFinite(v)) return DEFAULT_UI.bg_scrim;
  return Math.max(40, Math.min(95, Math.round(v)));
}

export function clampCardOpacity(v: number): number {
  if (!Number.isFinite(v)) return DEFAULT_UI.card_opacity;
  return Math.max(55, Math.min(100, Math.round(v)));
}

export function normalizeUiSettings(raw?: Partial<UiSettings> | null): UiSettings {
  return {
    theme: isValidUiTheme(raw?.theme) ? raw.theme : DEFAULT_UI.theme,
    density: isValidUiDensity(raw?.density) ? raw.density : DEFAULT_UI.density,
    bg_scrim: clampScrim(raw?.bg_scrim ?? DEFAULT_UI.bg_scrim),
    bg_rev: typeof raw?.bg_rev === 'number' && Number.isFinite(raw.bg_rev) && raw.bg_rev >= 0
      ? Math.trunc(raw.bg_rev)
      : 0,
    corners: isValidUiCorners(raw?.corners) ? raw.corners : DEFAULT_UI.corners,
    card_opacity: clampCardOpacity(raw?.card_opacity ?? DEFAULT_UI.card_opacity),
  };
}

export function applyUiToDom(
  ui: Pick<UiSettings, 'theme' | 'density' | 'bg_scrim' | 'corners' | 'card_opacity'>
): void {
  const root = document.documentElement;
  root.dataset.theme = ui.theme;
  root.dataset.density = ui.density;
  root.dataset.corners = ui.corners;
  root.style.setProperty('--bg-scrim', (clampScrim(ui.bg_scrim) / 100).toFixed(2));
  root.style.setProperty('--card-opacity', (clampCardOpacity(ui.card_opacity) / 100).toFixed(2));
}

export function saveUiLocal(
  ui: Pick<UiSettings, 'theme' | 'density' | 'bg_scrim' | 'corners' | 'card_opacity'>
): void {
  try {
    localStorage.setItem(
      UI_STORAGE_KEY,
      JSON.stringify({
        theme: ui.theme,
        density: ui.density,
        bg_scrim: clampScrim(ui.bg_scrim),
        corners: ui.corners,
        card_opacity: clampCardOpacity(ui.card_opacity),
      })
    );
  } catch {
    // ignore storage quota or privacy-mode errors
  }
}

export function setWebUiBgImage(objectUrl: string | null): void {
  const root = document.documentElement;
  if (objectUrl) {
    root.style.setProperty('--webui-bg-image', `url("${objectUrl}")`);
    root.classList.add('has-webui-bg');
  } else {
    root.style.removeProperty('--webui-bg-image');
    root.classList.remove('has-webui-bg');
  }
}
