export const partKinds = ['NORMAL', 'DISPLAY', 'FLOOR', 'DOORWAY', 'WEATHER_COVER'] as const
export const specialPartStyles = {
  FLOOR: { color: '#54d7a1', label: 'partFloor' },
  DOORWAY: { color: '#ffc265', label: 'partDoorway' },
  WEATHER_COVER: { color: '#65b9ff', label: 'partWeatherCover' },
  DISPLAY: { color: '#e698ff', label: 'partDisplay' },
} as const
export const partConditions = [
  'NORMAL', 'AT_DEPOT', 'ON_ROUTE_FORWARDS', 'ON_ROUTE_BACKWARDS', 'DOORS_CLOSED', 'DOORS_OPENED',
  'CHRISTMAS_LIGHT_RED', 'CHRISTMAS_LIGHT_YELLOW', 'CHRISTMAS_LIGHT_GREEN', 'CHRISTMAS_LIGHT_BLUE',
] as const
export const displayTypes = [
  'DESTINATION', 'ROUTE_NUMBER', 'DEPARTURE_INDEX', 'NEXT_STATION', 'NEXT_STATION_KCR',
  'NEXT_STATION_MTR', 'NEXT_STATION_UK', 'ROUTE_COLOR', 'ROUTE_COLOR_ROUNDED',
] as const
export const displayOptions = [
  'SINGLE_LINE', 'UPPER_CASE', 'SPACE_CJK', 'SCROLL_NORMAL', 'SCROLL_LIGHT_RAIL', 'SEVEN_SEGMENT',
  'ALIGN_LEFT_CJK', 'ALIGN_RIGHT_CJK', 'ALIGN_LEFT', 'ALIGN_RIGHT', 'ALIGN_TOP', 'ALIGN_BOTTOM', 'CYCLE_LANGUAGES',
] as const

export type PartPosition = [number, number, number]
export interface Mtr4Part {
  kind?: typeof partKinds[number]
  condition?: typeof partConditions[number]
  positions?: PartPosition[]
  flippedPositions?: PartPosition[]
  displayType?: typeof displayTypes[number]
  displayText?: string
  displayColor?: string
  displayColorCjk?: string
  displayXPadding?: number
  displayYPadding?: number
  displayMaxLineHeight?: number
  displayCjkSizeRatio?: number
  displayPadZeros?: number
  displayOptions?: typeof displayOptions[number][]
  openingFrom?: number
  openingUntil?: number
  closingFrom?: number
  closingUntil?: number
  flashOn?: number
  flashOff?: number
}

export interface InterCarModel {
  width: number
  height: number
  yOffset: number
  zOffset: number
  textures: (string | null)[]
}

export function editPartBehaviors(behaviors: Record<string, Mtr4Part> | undefined, ids: string[], patch?: Mtr4Part) {
  const updated = { ...behaviors }
  for (const id of ids) {
    if (patch) updated[id] = { ...updated[id], ...patch }
    else delete updated[id]
  }
  return Object.keys(updated).length ? updated : undefined
}

export function specialPartInstances(part: Mtr4Part, nativeModel: boolean) {
  const positions = part.positions ?? []
  const flipped = part.flippedPositions ?? []
  if (!positions.length && !flipped.length) return [{ offset: [0, 0, 0] as PartPosition, flipped: false }]

  function place([x, y, z]: PartPosition, mirrored: boolean) {
    // BBMODEL boxes and regions from the OBJ/MQO reader apply native offsets differently.
    const offset: PartPosition = [
      (nativeModel && !mirrored ? -x : x) / 16,
      (nativeModel ? y : -y) / 16,
      (!nativeModel && mirrored ? z : -z) / 16,
    ]
    return { offset, flipped: mirrored }
  }
  return [...positions.map(point => place(point, false)), ...flipped.map(point => place(point, true))]
}

export function newInterCarModel(): InterCarModel {
  return { width: 1.5, height: 2.25, yOffset: 1, zOffset: 0.5, textures: Array(6).fill(null) }
}
