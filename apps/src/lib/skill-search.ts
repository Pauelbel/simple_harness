type Metadata = { id: string; name: string; description: string }

// The source is the current profile's Skills shelf. A caller cannot select another scope.
export function skillSearch(shelf: () => readonly Metadata[]) {
  const normalize = (value: string) => value.normalize('NFC').toLowerCase().replaceAll('ё', 'е')
  return (query: string): Metadata[] => {
    if (typeof query !== 'string' || query.length > 160) return []
    const words = normalize(query).trim().split(/\s+/u)
    const matches: Metadata[] = []
    for (const { id, name, description } of shelf()) {
      const text = normalize(name + ' ' + description)
      if (words.every(word => text.includes(word))) matches.push({ id, name, description })
      if (matches.length === 20) break
    }
    return matches
  }
}
