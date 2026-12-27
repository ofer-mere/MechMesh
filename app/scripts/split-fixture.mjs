// split-fixture.mjs <output of "mechmesh view"> <folder>: writes view.json and findings.json
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'

const [source, folder] = process.argv.slice(2)
const both = JSON.parse(readFileSync(source, 'utf8'))
mkdirSync(folder, { recursive: true })
for (const name of ['view', 'findings']) writeFileSync(`${folder}/${name}.json`, JSON.stringify(both[name], null, 1) + '\n')
