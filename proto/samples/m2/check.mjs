// Checks the samples of milestone 2 against their schemas, in the way of ../check.mjs, which does the work.
//
//   node proto/samples/m2/check.mjs <app folder with node_modules> [-v]
import { dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const [app, ...rest] = process.argv.slice(2).sort((a, b) => a.startsWith('-') - b.startsWith('-'))
process.argv.splice(2, Infinity, ...(app ? [app, dirname(fileURLToPath(import.meta.url)), ...rest] : []))
await import('../check.mjs')
