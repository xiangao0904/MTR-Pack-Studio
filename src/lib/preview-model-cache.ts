interface LoadedPreview<T> {
  model: T
  bytes: number
}

interface PreviewLease<T> {
  ready: Promise<T>
  release(): void
}

interface CacheEntry<T> {
  ready: Promise<T>
  model?: T
  bytes: number
  readers: number
}

/** Share geometry and textures between a parsed model and the scenes that clone it. */
export class PreviewModelCache<T> {
  private entries = new Map<string, CacheEntry<T>>()
  private bytes = 0
  private closed = false
  private readonly maxEntries: number
  private readonly maxBytes: number
  private readonly dispose: (model: T) => void

  constructor(maxEntries: number, maxBytes: number, dispose: (model: T) => void) {
    this.maxEntries = maxEntries
    this.maxBytes = maxBytes
    this.dispose = dispose
  }

  get overBudget() {
    return this.entries.size > this.maxEntries || this.bytes > this.maxBytes
  }

  acquire(key: string, load: () => Promise<LoadedPreview<T>>): PreviewLease<T> {
    const existing = this.entries.get(key)
    const entry: CacheEntry<T> = existing ?? { ready: Promise.resolve().then(load).then(
      ({ model, bytes }) => {
        if (this.entries.get(key) !== entry) {
          this.dispose(model)
        } else {
          entry.model = model
          entry.bytes = bytes
          this.bytes += bytes
          this.trim()
        }
        return model
      },
      (error: unknown) => {
        if (this.entries.get(key) === entry) this.entries.delete(key)
        throw error
      },
    ), bytes: 0, readers: 0 }
    entry.readers++
    this.entries.delete(key)
    this.entries.set(key, entry)
    this.trim()
    let released = false
    return {
      ready: entry.ready,
      release: () => {
        if (released) return
        released = true
        entry.readers--
        this.trim()
      },
    }
  }

  close() {
    this.closed = true
    this.trim()
  }

  private trim() {
    for (const [key, entry] of this.entries) {
      if (!this.closed && !this.overBudget) break
      if (entry.readers) continue
      this.entries.delete(key)
      this.bytes -= entry.bytes
      if (entry.model !== undefined) this.dispose(entry.model)
    }
  }
}
