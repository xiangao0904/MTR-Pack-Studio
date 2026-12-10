import type { ContentIdentity, ValidationIssue } from './projects'

export function validationContent(issue: ValidationIssue): ContentIdentity | undefined {
  if (issue.content) return issue.content
  if (issue.eyeCandyId) return { kind: 'eye_candy', id: issue.eyeCandyId }
  if (issue.signId) return { kind: 'sign', id: issue.signId }
  if (issue.railId) return { kind: 'rail', id: issue.railId }
  if (issue.trainId) return { kind: 'train', id: issue.trainId }
}

export function sameContent(
  first: ContentIdentity | null | undefined,
  second: ContentIdentity,
): boolean {
  return first?.kind === second.kind && first.id === second.id
}
