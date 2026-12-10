import type { ModelFormat, ModelLayer, ModelPartSummary } from './projects'

export interface PartTreeNode { id: string; name: string; partIds: string[]; children: PartTreeNode[] }
export interface VisibilityTarget { layerId: string | null; partIds?: string[] }

export function setModelVisibility(layers: ModelLayer[], targets: VisibilityTarget[], visible: boolean) {
  const byId = new Map(layers.map(layer => [layer.id, layer]))
  for (const { layerId, partIds } of targets) {
    if (layerId === null) {
      for (const layer of layers) layer.visible = visible
      continue
    }
    const layer = byId.get(layerId)
    if (!layer) continue
    if (!partIds) {
      layer.visible = visible
      continue
    }
    if (visible) layer.visible = true
    if (!layer.visible) continue
    const hidden = new Set(layer.hiddenParts)
    for (const id of partIds) {
      if (visible) hidden.delete(id)
      else hidden.add(id)
    }
    layer.hiddenParts = [...hidden]
  }
}

function objectId(part: ModelPartSummary, format?: ModelFormat): string {
  // MQO IDs share the source object's index across material runs.
  if (format === 'mqo') return part.id.match(/^part-\d+(?=-(?:default|\d+)$)/)?.[0] ?? part.id
  return part.objGroup ?? part.id
}

/** Preserve source objects and organize other parts by their name paths. */
export function buildPartTree(parts: ModelPartSummary[], format?: ModelFormat): PartTreeNode[] {
  if (format === 'obj' || format === 'mqo') {
    const groups = new Map<string, PartTreeNode>()
    for (const part of parts) {
      const id = objectId(part, format)
      const node = groups.get(id)
      if (node) node.partIds.push(part.id)
      else groups.set(id, { id, name: part.name, partIds: [part.id], children: [] })
    }
    return [...groups.values()]
  }
  const counts = new Map<string, number>()
  for (const part of parts) { const prefix = part.name.split('_')[0]!; counts.set(prefix, (counts.get(prefix) || 0) + 1) }
  const roots: PartTreeNode[] = []
  for (const part of parts) {
    const segments = part.name.split(/\/|::/).filter(Boolean)
    if (segments.length === 1 && part.name.includes('_') && (counts.get(part.name.split('_')[0]!) || 0) > 1) segments.unshift(part.name.split('_')[0]!)
    let siblings = roots
    let path = ''
    for (const name of segments.slice(0, -1)) {
      path += `/${name}`
      let group = siblings.find(node => node.id === `group:${path}`)
      if (!group) { group = { id: `group:${path}`, name, partIds: [], children: [] }; siblings.push(group) }
      group.partIds.push(part.id); siblings = group.children
    }
    siblings.push({ id: part.id, name: segments.at(-1) || part.name, partIds: [part.id], children: [] })
  }
  return roots
}

export function partSelectionIds(parts: ModelPartSummary[] | undefined, partId: string, format?: ModelFormat): string[] {
  if (!partId) return []
  if (!parts) return [partId]
  const selected = parts.find(part => part.id === partId)
  const group = selected ? objectId(selected, format) : partId
  const matches = parts.filter(part => objectId(part, format) === group)
  return matches.length ? matches.map(part => part.id) : [partId]
}

export function flattenPartTree(nodes: PartTreeNode[], collapsed: Set<string>, query = '', depth = 0): (PartTreeNode & { depth: number })[] {
  const search = query.trim().toLowerCase()
  const matches = (node: PartTreeNode): boolean => node.name.toLowerCase().includes(search) || node.children.some(matches)
  return nodes.filter(node => !search || matches(node)).flatMap(node => [
    { ...node, depth },
    ...(node.children.length && (search || !collapsed.has(node.id)) ? flattenPartTree(node.children, collapsed, node.name.toLowerCase().includes(search) ? '' : query, depth + 1) : []),
  ])
}
