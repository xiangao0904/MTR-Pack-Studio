export const doorPresets = ['standard', 'standardSlow', 'constant', 'plugFast', 'plugSlow'] as const
export type DoorPreset = typeof doorPresets[number]
export type DoorDirection = 'opening' | 'closing'
export type DoorSide = 'left' | 'right'

export interface DoorAnimation {
  side: DoorSide
  preset: DoorPreset
  outward: number
  longitudinal: number
  mtr3Enabled: boolean
}

export interface DoorPreviewTarget {
  layerId: string
  assetId: string
  partIds: string[]
  name: string
}

export interface DoorPreviewOffset extends Omit<DoorPreviewTarget, 'name'> {
  x: number
  z: number
}

export function clampDoorProgress(value: number) {
  return Math.min(1, Math.max(0, value))
}

function smooth(from: number, to: number, start: number, end: number, progress: number) {
  const fraction = clampDoorProgress((progress - start) / (end - start))
  return from + (to - from) * (1 - Math.cos(Math.PI * fraction)) / 2
}

export function doorOffset(
  preset: DoorPreset,
  direction: DoorDirection,
  side: DoorSide,
  progress: number,
  outward: number,
  longitudinal: number,
) {
  // MTR 4.0.5 DoorAnimationType. The mesh position is relative to its authored closed pose.
  const time = clampDoorProgress(progress)
  const distance = Math.abs(longitudinal)
  let x = 0
  let z = smooth(0, distance, 0, 0.5, time)
  switch (preset) {
    case 'constant':
      z = distance * clampDoorProgress(time / 0.5)
      break
    case 'standardSlow':
      if (direction === 'closing') {
        const stop = 1 / 16
        z = time > 0.2 ? smooth(stop, distance, 0.2, 0.5, time) : smooth(0, stop, 0, 0.1, time)
      }
      break
    case 'plugFast':
      x = outward * clampDoorProgress(time / 0.05)
      z = Math.max(0, smooth(-distance, distance, -0.5, 0.5, time))
      break
    case 'plugSlow':
      x = smooth(0, outward, 0, 0.1, time)
      if (direction === 'opening') z = smooth(0, distance, 0.05, 0.5, time)
      else {
        const stop = 2 / 16
        z = time > 0.5 ? smooth(stop, distance, 0.5, 1, time) : smooth(0, stop, 0.05, 0.3, time)
      }
      break
  }
  return {
    x: side === 'left' ? x : -x,
    z: longitudinal === 0 ? 0 : Math.sign(longitudinal) * z,
  }
}
