import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'
import Ajv2020, { type AnySchema } from 'ajv/dist/2020'
import { describe, expect, it } from 'vitest'
import { countLine, LEVELS, worst } from '../../src/map/words'
import { bigProject, fixtures, read } from '../fixtures'

const APP = resolve(__dirname, '../..')
const ajv = new Ajv2020({ allErrors: true, strict: true, allowUnionTypes: true })
const check = (name: string) => ajv.compile(read(APP, '../proto', `${name}.schema.json`) as AnySchema)
const isView = check('system-view')
const isFindings = check('findings')

describe('the data', () => {
  it.each(fixtures)('$name follows the schemas in proto/', ({ view, findings }) => {
    expect(isView(view), JSON.stringify(isView.errors)).toBe(true)
    expect(isFindings(findings), JSON.stringify(isFindings.errors)).toBe(true)
  })
  it('the made-up big project follows them too', () => {
    const { view, findings } = bigProject(300)
    expect(view.parts).toHaveLength(300)
    expect(isView(view), JSON.stringify(isView.errors?.slice(0, 3))).toBe(true)
    expect(isFindings(findings)).toBe(true)
  })
  it('the schemas refuse a field that they do not know', () => {
    const [first] = fixtures
    expect(isView({ ...first?.view, extra: 1 })).toBe(false)
    expect(isFindings({ ...first?.findings, extra: 1 })).toBe(false)
  })
  it.each(['system-view', 'findings'])('every field of %s has a description', (name) => {
    const missing: string[] = []
    const walk = (x: unknown, path: string) => {
      if (typeof x !== 'object' || x === null) return
      for (const [key, value] of Object.entries(x)) {
        if (key === 'properties')
          for (const [field, s] of Object.entries(value as Record<string, { description?: string; $ref?: string }>)) if (!s.description && !s.$ref) missing.push(`${path}/${field}`)
        walk(value, `${path}/${key}`)
      }
    }
    walk(read(APP, '../proto', `${name}.schema.json`), '')
    expect(missing).toEqual([])
  })
  it('the TypeScript types come from these schemas', () => {
    execFileSync(process.execPath, ['scripts/make-types.mjs', '--check'], { cwd: APP })
  })
  it.each(fixtures)('$name: the counts are the numbers of findings', ({ findings }) => {
    for (const { level } of LEVELS) expect(findings.counts[level]).toBe(findings.findings.filter((f) => f.level === level).length)
  })
})

describe('the words', () => {
  it('count as the command line does', () => {
    expect(countLine({ error: 2, warning: 0, 'not-checked': 5, placeholder: 2, notice: 2, accepted: 1 })).toBe('2 errors, 0 warnings, 5 not checked, 2 about invented values, 2 to know')
  })
  it('the worst level wins', () => {
    expect(worst(['notice', 'error', 'warning'])).toBe('error')
    expect(worst(['accepted', 'placeholder', 'not-checked'])).toBe('not-checked')
    expect(worst([])).toBeNull()
  })
})
