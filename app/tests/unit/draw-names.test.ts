// The app knows no part, no link, no port type and no port class by name: all of that is data. This test reads the source
// of the app and looks for the ids of the core library and of the vocabulary.
import { readdirSync, readFileSync } from 'node:fs'
import { extname, join, relative, resolve } from 'node:path'
import ts from 'typescript'
import { describe, expect, it } from 'vitest'
import { itemKinds } from '../samples'

const APP = resolve(__dirname, '../..')
const REPO = resolve(APP, '..')
const text = (path: string) => readFileSync(path, 'utf8').replaceAll('\r\n', '\n')
const filesIn = (folder: string): string[] =>
  readdirSync(folder, { withFileTypes: true, recursive: true }).filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name))

/** The keys directly under a top-level key of a YAML file. Only the two simple files that this test reads are written so. */
function keysUnder(file: string, top: string): string[] {
  const lines = text(file).split('\n')
  const from = lines.indexOf(`${top}:`)
  if (from < 0) throw new Error(`${file} has no ${top}`)
  const to = lines.findIndex((l, i) => i > from && /^\S/.test(l) && !l.startsWith('#'))
  return lines.slice(from + 1, to < 0 ? undefined : to).flatMap((l) => /^ {2}([a-z0-9-]+):/.exec(l)?.[1] ?? [])
}

const library = filesIn(join(REPO, 'library')).filter((f) => extname(f) === '.yaml').flatMap((f) => /^id: *"?([a-z0-9-]+)"?/m.exec(text(f))?.[1] ?? [])
const vocabulary = join(REPO, 'format/vocabulary/port-types.yaml')
const [classes, types] = [keysUnder(vocabulary, 'classes'), keysUnder(vocabulary, 'types')]
const ids = new Set([...library, ...classes, ...types])

/** Ordinary words that are also an id. Each stands here with its reason, and only for its file. */
const BY_CHANCE: { file: string; id: string; why: string }[] = [
  { file: 'src/window/MapView.tsx', id: 'air', why: 'the shape of a link, one of the four of the system view' },
  { file: 'src/window/style.css', id: 'air', why: 'the style of that shape' },
  { file: 'src/window/run/traffic.ts', id: 'bytes', why: 'the kind of an item as proto/contract.schema.json names it, the only one with a drawing of its own' },
]

/** All texts of a program file: in quotes, in templates and between tags. Comments are not looked at. */
function textsOf(file: string, source: string): string[] {
  const out: string[] = []
  const walk = (n: ts.Node) => {
    if (ts.isStringLiteralLike(n) || ts.isTemplateHead(n) || ts.isTemplateMiddleOrTemplateTail(n) || ts.isJsxText(n)) out.push(n.text)
    ts.forEachChild(n, walk)
  }
  walk(ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS))
  return out
}

/** A text that is an id, with or without the name of a library; or a list of class names with an id among them. */
function namesIn(file: string, source: string): string[] {
  if (file.endsWith('.css')) return [...source.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/\.([a-z][a-z0-9-]*)/g)].flatMap((m) => (ids.has(m[1] ?? '') ? [m[1] ?? ''] : []))
  if (file.endsWith('.html')) return [...source.matchAll(/["'>]([^"'<>]*)["'<]/g)].flatMap((m) => (ids.has((m[1] ?? '').trim()) ? [(m[1] ?? '').trim()] : []))
  return textsOf(file, source).flatMap((t) => {
    const whole = t.trim().replace(/^[a-z][a-z0-9-]*\//, '')
    if (ids.has(whole)) return [whole]
    const words = t.trim().split(/\s+/)
    return words.length > 1 && words.length <= 4 && words.every((w) => /^[a-z][a-z0-9-]*$/.test(w)) ? words.filter((w) => ids.has(w)) : []
  })
}

const sources = filesIn(join(APP, 'src'))
  .filter((f) => ['.ts', '.tsx', '.css', '.html', '.cts'].includes(extname(f)) && !f.endsWith('.gen.ts'))
  .map((f) => ({ file: relative(APP, f).replaceAll('\\', '/'), source: text(f) }))

describe('no part, link, port type or port class is named in the app', () => {
  it('reads the ids and the source', () => {
    // Known ids of each kind, so that a changed file form cannot make this test look for nothing.
    expect(library).toEqual(expect.arrayContaining(['battery', 'serial-cable']))
    expect(classes).toEqual(expect.arrayContaining(['bytes', 'power']))
    expect(types).toEqual(expect.arrayContaining(['uart', 'can-fd']))
    expect(sources.map((s) => s.file)).toEqual(expect.arrayContaining(['src/map/drawing.ts', 'src/window/MapView.tsx', 'src/window/draw.css', 'src/shell/main.ts']))
  })
  it('finds a name where there is one', () => {
    expect(namesIn('x.ts', "const a = 'gps-receiver'")).toEqual(['gps-receiver'])
    expect(namesIn('x.ts', "const a = part.type === 'lib/gps-receiver'")).toEqual(['gps-receiver'])
    expect(namesIn('x.tsx', 'const a = <b className={`hub ${x ? "power" : ""}`}>uart</b>')).toEqual(['power', 'uart'])
    expect(namesIn('x.ts', "line('cable power', 'Power')")).toEqual(['power'])
    expect(namesIn('x.css', '.hub.power { color: red } /* .uart */')).toEqual(['power'])
    expect(namesIn('x.ts', "// it is not 'uart'\nconst a = 'the battery of this part is empty'")).toEqual([])
  })
  it('the run view names no kind of item but bytes, not even as the name of a field', () => {
    const kinds = itemKinds().filter((k) => k !== 'bytes')
    const named = (file: string, source: string) => {
      const out = textsOf(file, source).filter((t) => kinds.includes(t))
      const walk = (n: ts.Node) => {
        if (ts.isIdentifier(n) && kinds.includes(n.text)) out.push(n.text)
        ts.forEachChild(n, walk)
      }
      walk(ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX))
      return out
    }
    expect(kinds).toContain('can')
    expect(named('x.tsx', "const a = item.can; if ('level' in item) b() // a request")).toEqual(['level', 'can'])
    const run = sources.filter((s) => /^src\/(window\/run\/.*\.tsx?|shared\/run\.ts|shell\/runs\.ts)$/.test(s.file))
    expect(run.length).toBeGreaterThan(8)
    expect(run.flatMap((s) => named(s.file, s.source).map((k) => `${s.file} ${k}`))).toEqual([])
  })
  it('the source of the whole app', () => {
    const hits = sources.flatMap(({ file, source }) => namesIn(file, source).map((id) => ({ file, id })))
    expect(hits.filter((h) => !BY_CHANCE.some((c) => c.file === h.file && c.id === h.id))).toEqual([])
  })
})
