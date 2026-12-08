/** Pure helpers for consist reordering. */

/** Move one slot into the target slot in place, so Vue keeps tracking the same array. */
export function moveConsistItem<T>(items: T[], from: number, to: number): boolean {
  if (!Number.isInteger(from) || !Number.isInteger(to) || from === to || from < 0 || to < 0 || from >= items.length || to >= items.length) return false
  const [item] = items.splice(from, 1)
  items.splice(to, 0, item as T)
  return true
}

/** Find the closest row first, then the closest card within it. */
export function nearestConsistSlot(centers: { x: number; y: number }[], clientX: number, clientY: number): number {
  let nearest = -1
  let closestRow = Infinity
  let closestColumn = Infinity
  for (const [index, center] of centers.entries()) {
    const rowDistance = Math.abs(center.y - clientY)
    const columnDistance = Math.abs(center.x - clientX)
    if (rowDistance < closestRow || (rowDistance === closestRow && columnDistance < closestColumn)) {
      closestRow = rowDistance
      closestColumn = columnDistance
      nearest = index
    }
  }
  return nearest
}
