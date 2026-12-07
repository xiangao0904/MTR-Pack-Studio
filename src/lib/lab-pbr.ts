export const MAX_LAB_DIELECTRIC = 229
export const DEFAULT_LAB_F0 = 10
export const LAB_PREVIEW_IOR = 100
const previewIorF0 = ((LAB_PREVIEW_IOR - 1) / (LAB_PREVIEW_IOR + 1)) ** 2

export function labSpecularFactor(green: number) {
  return green / 255 / previewIorF0
}
