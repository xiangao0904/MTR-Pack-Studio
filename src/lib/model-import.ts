interface ModelImportDialogs {
  chooseModelFile(): Promise<string | null>
  analyzeModelImport(path: string, overrides: Record<string, string>): Promise<{ missingDependencies: string[] }>
  chooseModelDependency(name: string): Promise<string | null>
  unresolvedDependency(name: string): string
}

export async function prepareModelImport(dialogs: ModelImportDialogs) {
  const path = await dialogs.chooseModelFile()
  if (!path) return null

  // The native importer matches replacement paths by their dependency basename.
  const overrides: Record<string, string> = Object.create(null)
  for (;;) {
    const { missingDependencies } = await dialogs.analyzeModelImport(path, overrides)
    if (!missingDependencies.length) return { path, overrides }

    const names = new Set(missingDependencies.map(missing => missing.split(/[\\/]/).pop() || missing))
    for (const name of names) {
      if (Object.hasOwn(overrides, name)) throw new Error(dialogs.unresolvedDependency(name))
      const replacement = await dialogs.chooseModelDependency(name)
      if (!replacement) return null
      overrides[name] = replacement
    }
  }
}
