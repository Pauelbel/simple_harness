// The renderer can request only the fixed, offline queue report.
import {cp, copyFile, mkdir} from 'node:fs/promises'
import {dirname, resolve, join} from 'node:path'
import {fileURLToPath} from 'node:url'
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../apps')
const target=join(root,'src-tauri/target/browser-report')
await mkdir(target,{recursive:true})
await copyFile(process.execPath,join(target,'node.exe'))
await copyFile(join(root,'src-tauri/browser-report.cjs'),join(target,'report.cjs'))
await cp(join(root,'node_modules/playwright-core'),join(target,'playwright-core'),{recursive:true})
