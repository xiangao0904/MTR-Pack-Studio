export const doorPresets = [
  'standard', 'standardSlow', 'constant', 'plugFast', 'plugSlow',
  'plugSlow2', 'plugSlow3', 'bouncy1', 'bouncy2', 'mlr', 'r179', 'r211',
] as const
export type DoorPreset = typeof doorPresets[number]
export type DoorDirection = 'opening' | 'closing'
export type DoorSide = 'left' | 'right'

export function isPlugDoor(preset: DoorPreset) {
  return preset === 'plugFast' || preset === 'plugSlow' || preset === 'plugSlow2' || preset === 'plugSlow3'
}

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
    case 'plugSlow2':
    case 'plugSlow3': {
      const halfDuration = preset === 'plugSlow2' ? 0.75 : 1
      x = outward * clampDoorProgress(time / 0.05)
      z = smooth(-distance, distance, -halfDuration, halfDuration, time)
      break
    }
    case 'bouncy1':
      if (direction === 'opening') {
        z = time > 0.4 ? smooth(distance - 1 / 16, distance - 0.5 / 16, 0.4, 0.5, time)
          : smooth(-distance + 1 / 16, distance - 1 / 16, -0.4, 0.4, time)
      } else if (time > 0.2) z = smooth(1 / 16, distance - 0.5 / 16, 0.2, 0.5, time)
      else if (time > 0.1) z = smooth(1.5 / 16, 1 / 16, 0.1, 0.2, time)
      else z = smooth(-1.5 / 16, 1.5 / 16, -0.1, 0.1, time)
      break
    case 'bouncy2':
      if (direction === 'opening') {
        z = time > 0.4 ? smooth(distance - 0.5 / 16, distance, 0.4, 0.5, time)
          : smooth(-distance + 0.5 / 16, distance - 0.5 / 16, -0.4, 0.4, time)
      } else if (time > 0.3) z = smooth(1 / 16, distance, 0.3, 0.5, time)
      else if (time > 0.1) z = smooth(3 / 16, 1 / 16, 0.1, 0.3, time)
      else z = smooth(-3 / 16, 3 / 16, -0.1, 0.1, time)
      break
    case 'r179':
      if (direction === 'opening') {
        z = time > 0.4 ? smooth(distance - 1 / 16, distance - 0.5 / 16, 0.4, 0.6, time)
          : smooth(-distance + 1 / 16, distance - 1 / 16, -0.4, 0.4, time)
      } else z = time > 0.2 ? smooth(1 / 16, distance - 0.5 / 16, 0.2, 0.6, time)
        : smooth(-1.5 / 16, 1.5 / 16, -0.4, 0.4, time)
      break
    case 'mlr':
    case 'r211':
      if (direction === 'opening' || preset === 'r211') {
        z = distance * clampDoorProgress((time - 0.2) / 0.5)
      } else if (time > 0.25) z = Math.min((time - 0.25) * 2 * distance + 2.5 / 16, distance)
      else if (time > 0.2) z = smooth(1.5 / 16, 3.5 / 16, 0.2, 0.3, time)
      else z = (1.5 / 16) * Math.min(time / 0.1, 1)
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
    z: longitudinal === 0 ? 0 : Math.sign(longitudinal) * Math.abs(z),
  }
}
