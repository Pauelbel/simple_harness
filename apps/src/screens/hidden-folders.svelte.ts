import { listHiddenFolder, readHiddenFile, type HiddenFolder } from '../lib/bridge'

// An undefined value is a folder we know about but haven't opened yet.
type Tree = Map<string, HiddenFolder | undefined>
type Preview = { path: string; text: string; error: string }

async function load(tree: Tree, path: string) {
  const contents = await listHiddenFolder(path)
  tree.set(path, contents)
  for (const folder of contents.folders) tree.set(folder, undefined)
}

async function read(path: string): Promise<Preview> {
  try {
    return { path, text: await readHiddenFile(path), error: '' }
  } catch (error) {
    return { path, text: '', error: error instanceof Error ? error.message : String(error) }
  }
}

export function createHiddenFolders() {
  let tree = $state.raw<Tree>(new Map())
  let preview = $state.raw<Preview>()

  async function expand(path: string) {
    if (!tree.has(path) || tree.get(path)) return
    const next = new Map(tree)
    await load(next, path)
    tree = next
  }

  async function refresh(roots: string[], expanded: Set<string>, selected: string) {
    const next: Tree = new Map(roots.map(path => [path, undefined]))
    let failure
    // Visit only expanded branches and the selected folder's ancestors.
    // Opening the notebook must not walk Git objects or read file bodies.
    for (const path of next.keys()) {
      if (!expanded.has(path) && selected !== path && !selected.startsWith(path + '/')) continue
      try { await load(next, path) }
      catch (error) { failure ??= error }
    }
    const file = preview?.path
    preview = file && next.get(selected)?.files.includes(file) ? await read(file) : undefined
    tree = next
    return failure
  }

  return {
    get tree() { return tree },
    get preview() { return preview },
    clear() { tree = new Map(); preview = undefined },
    closeFile() { preview = undefined },
    async openFile(path: string) { preview = await read(path) },
    expand, refresh,
  }
}
