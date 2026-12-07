export type PreviewRenderMode = 'studio' | 'material' | 'minecraft'
export interface ViewportSettings {
  cloudCover: number
  skyHaze: number
  shadowQuality: 'standard' | 'high'
  lightAzimuth: number
  lightElevation: number
  sunAzimuthOffset: number
  timeOfDay: number
  lightSize: number
  indirectIntensity: number
  lightIntensity: number
  environmentIntensity: number
  ambientOcclusion: boolean
  pixelTextures: boolean
  ground: boolean
}
export const renderModes: PreviewRenderMode[] = ['studio', 'material', 'minecraft']
export function formatTimeOfDay(value:number) { const minutes=Math.round(value*60)%(24*60);return `${String(Math.floor(minutes/60)).padStart(2,'0')}:${String(minutes%60).padStart(2,'0')}` }
export function defaultViewportSettings(mode: PreviewRenderMode): ViewportSettings {
  return { cloudCover: .55, skyHaze: .35, lightSize: mode === 'minecraft' ? 2 : 12, indirectIntensity: 1, ambientOcclusion: true, pixelTextures: false, shadowQuality: 'standard', lightAzimuth: 135, lightElevation: mode === 'minecraft' ? 38 : 50, sunAzimuthOffset: 0, timeOfDay: 12, lightIntensity: 3, environmentIntensity: 0.8, ground: true }
}
export function normalizeViewportSettings(mode: PreviewRenderMode, value: unknown): ViewportSettings {
  const defaults = defaultViewportSettings(mode)
  const input = value && typeof value === 'object' ? value as Partial<ViewportSettings> : {}
  const number = (key: keyof ViewportSettings, min: number, max: number) => typeof input[key] === 'number' && Number.isFinite(input[key]) ? Math.min(max, Math.max(min, input[key] as number)) : defaults[key] as number
  return { cloudCover: number('cloudCover', 0, 1), skyHaze: number('skyHaze', 0, 1), lightSize: number('lightSize', .1, 30), indirectIntensity: number('indirectIntensity', 0, 2), ambientOcclusion: typeof input.ambientOcclusion === 'boolean' ? input.ambientOcclusion : true, pixelTextures: input.pixelTextures === true, shadowQuality: input.shadowQuality === 'high' ? 'high' : 'standard', lightAzimuth: number('lightAzimuth', 0, 360), lightElevation: number('lightElevation', 10, 85), sunAzimuthOffset: number('sunAzimuthOffset', 0, 360), timeOfDay: number('timeOfDay', 0, 24), lightIntensity: number('lightIntensity', 0, 8), environmentIntensity: number('environmentIntensity', 0, 3), ground: typeof input.ground === 'boolean' ? input.ground : defaults.ground }
}
export function loadViewportPreferences() {
  let saved: Record<string, unknown> = {}
  try { saved = JSON.parse(localStorage.getItem('mtr-pack-studio:viewport-settings') || '{}') || {} } catch { /* Restore defaults if preferences are damaged. */ }
  return Object.fromEntries(renderModes.map(mode => [mode, normalizeViewportSettings(mode, saved[mode])])) as Record<PreviewRenderMode, ViewportSettings>
}
