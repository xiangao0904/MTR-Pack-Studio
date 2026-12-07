/** A new viewport can decide from the model and persisted thumbnail alone. */
export function needsThumbnail(signature: string | undefined, savedSignature: string | undefined): boolean {
  return signature !== undefined && signature !== savedSignature
}
