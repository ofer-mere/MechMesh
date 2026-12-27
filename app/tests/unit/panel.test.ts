// What the panel shows and sends, without a window. The inputs are drawn to text with React's own server renderer.
import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createElement, type ReactElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { beforeAll, describe, expect, it, vi } from 'vitest'
import type { Refusal } from '../../src/shared/edit.gen'
import type { EditBridge, Library, Operation, Values } from '../../src/shared/editing'
import type { Finding } from '../../src/shared/findings.gen'
import type { Field } from '../../src/shared/library.gen'
import type { Bridge } from '../../src/shared/source'
import type { Thing, Value } from '../../src/shared/values.gen'
import { emptied, findingsAt, groupsOf, hintOf, namedKey, opsFor, type Group } from '../../src/window/panel/values'

const ON: Thing = { kind: 'part', path: 'a' }
const value = (key: Value['key'], text: string | null, from: Value['from'] = text === null ? 'nobody' : 'project', more: Partial<Value> = {}): Value => ({ key, text, from, can_set: true, why_not: null, variants: [], ...more })
const field = (key: Field['key'], kind: string, more: Partial<Field> = {}): Field => ({ key, kind, help: null, unit: null, default: null, least: null, most: null, choices: [], needed: false, ...more })
const valuesOf = (on: Thing, values: Value[], type: string | null = null): Values => ({ form: 'values-1', complete: true, things: [{ on, type, values }] })
const libraryOf = (more: Partial<Library['fields']> = {}, parts: Library['parts'] = []): Library => ({ form: 'library-1', classes: [], parts, links: [], fields: { project: [], body: [], part: [], port: [], link: [], ...more } })
const only = (groups: Group[] | null): Group => {
  const [group, second] = groups ?? []
  if (!group || second) throw new Error('one group was expected')
  return group
}
const id = (...key: string[]) => JSON.stringify(key)

describe('values and their fields', () => {
  const part = {
    type: 'x/thing',
    ports: [
      { name: 'p', count: 8, fields: [field(['speed'], 'quantity', { default: '5m' })] },
      { name: 'pin', count: null, fields: [field(['speed'], 'whole')] },
    ],
    fields: [field(['settings', 'rate'], 'quantity', { least: '1Hz', most: '9Hz' }), field(['way'], 'choice', { choices: ['one', 'two'] })],
  } as unknown as Library['parts'][number]
  const library = libraryOf({ part: [field(['way'], 'choice')], port: [field(['speed'], 'text'), field(['pull'], 'x-new')], link: [field(['from', '*', 'loss'], 'quantity')] }, [part])
  const kinds = (on: Thing, values: Value[], type: string | null = 'x/thing') => groupsOf(valuesOf(on, values, type), library, on)?.flatMap((g) => g.rows.map((r) => r.field.kind))

  it('take the field of the type before the general one, and a port the one of its own name', () => {
    expect(kinds(ON, [value(['settings', 'rate'], '5Hz'), value(['way'], null)])).toEqual(['quantity', 'choice'])
    expect(groupsOf(valuesOf(ON, [value(['way'], null)], 'x/thing'), library, ON)?.[0]?.rows[0]?.field.choices).toEqual(['one', 'two'])
    expect(kinds({ kind: 'port', path: 'a.p3' }, [value(['speed'], null)])).toEqual(['quantity'])
    expect(kinds({ kind: 'port', path: 'a.pin' }, [value(['speed'], null)])).toEqual(['whole'])
    expect(kinds({ kind: 'port', path: 'a.other' }, [value(['speed'], null)])).toEqual(['text'])
  })
  it('a star stands for any one name, and a value without a field is text', () => {
    expect(kinds({ kind: 'link', path: 'c' }, [value(['from', 'a.b', 'loss'], null), value(['from', 'loss'], null)], null)).toEqual(['quantity', 'text'])
  })
  it('a thing without values can only be looked at', () => {
    expect(groupsOf(valuesOf(ON, []), library, { kind: 'body', path: 'a' })).toBeNull()
    expect(groupsOf(null, library, ON)).toBeNull()
  })
  it('say in words what fits', () => {
    expect(hintOf(field(['x'], 'quantity', { least: '1Hz', most: '9Hz', unit: 'Hz' }))).toBe('1Hz to 9Hz')
    expect(hintOf(field(['x'], 'quantity', { least: '0m' }))).toBe('at least 0m')
    expect(hintOf(field(['x'], 'quantity', { unit: 'deg' }))).toBe('with a unit, such as deg')
    expect(hintOf(field(['x'], 'text'))).toBeNull()
  })
})

describe('what is sent', () => {
  const group = only(groupsOf(valuesOf(ON, [value(['settings', 'own'], '5'), value(['settings', 'usual'], '7', 'type'), value(['settings', 'none'], null)]), null, ON))
  const set = (key: string, typed: string): Operation => ({ set: { on: ON, key: ['settings', key], typed } })
  const unset = (key: string): Operation => ({ unset: { on: ON, key: ['settings', key] } })

  it('exactly what was typed, also when it looks wrong', () => {
    expect(opsFor(ON, group, { [id('settings', 'none')]: ' <b>5 V ' })).toEqual([set('none', ' <b>5 V ')])
    expect(opsFor(ON, group, { [id('settings', 'usual')]: '7' })).toEqual([set('usual', '7')]) // a person may write the usual value down
  })
  it('nothing, if nothing changed', () => {
    expect(opsFor(ON, group, { [id('settings', 'own')]: '5', [id('settings', 'usual')]: '', [id('settings', 'none')]: '' })).toEqual([])
  })
  it('an empty input takes the value out', () => {
    expect(opsFor(ON, group, { [id('settings', 'own')]: '' })).toEqual([unset('own')])
  })
  it('the place on Earth is one request with both values, and goes as one', () => {
    const P: Thing = { kind: 'project', path: '' }
    const at = (a: string | null, b: string | null) => only(groupsOf(valuesOf(P, [value(['world', 'origin', 'latitude'], a), value(['world', 'origin', 'longitude'], b)]), null, P))
    expect(at(null, null).together).toBe(true)
    expect(opsFor(P, at(null, null), { [id('world', 'origin', 'latitude')]: '1deg', [id('world', 'origin', 'longitude')]: '2deg' })).toEqual([
      { set: { on: P, key: ['world', 'origin', 'latitude'], typed: '1deg' } },
      { set: { on: P, key: ['world', 'origin', 'longitude'], typed: '2deg' } },
    ])
    expect(opsFor(P, at('1deg', '2deg'), emptied(at('1deg', '2deg')))).toEqual([{ unset: { on: P, key: ['world', 'origin'] } }])
  })
})

describe('findings', () => {
  const finding = (text: string, place = 'a', on: Finding['on'] = ON): Finding => ({ level: 'error', rule: 'bad-value', text, file: null, line: null, variant: null, place, on })
  it('stand at their value, by the place or by the first word', () => {
    const rows = groupsOf(valuesOf(ON, [value(['settings', 'rate'], '5V'), value(['at'], null)]), null, ON)?.flatMap((g) => g.rows) ?? []
    const all = [finding('rate: this is a voltage'), finding('no word for it'), finding('x', 'a.settings.rate'), finding('rate: of another', 'b', { kind: 'part', path: 'b' })]
    expect(rows.map((r) => findingsAt(r, rows, ON, all).length)).toEqual([2, 0])
  })
  it('of two values with one name, at the one that is written', () => {
    const L: Thing = { kind: 'link', path: 'c' }
    const rows = groupsOf(valuesOf(L, [value(['loss'], null), value(['from', 'a.b', 'loss'], '5V')]), null, L)?.flatMap((g) => g.rows) ?? []
    expect(rows.map((r) => findingsAt(r, rows, L, [finding('loss: wrong', 'c', L)]).length)).toEqual([0, 1])
  })
  it('that name a value of the project lead there', () => {
    const P: Thing = { kind: 'project', path: '' }
    const groups = groupsOf(valuesOf(P, [value(['name'], 'x'), value(['world', 'seed'], '1'), value(['world', 'origin', 'latitude'], null)]), null, P)
    expect(namedKey('it receives satellites, so world.origin must say where it is', groups)).toBe('world.origin')
    expect(namedKey('world.origin.latitude is missing.', groups)).toBe('world.origin')
    expect(namedKey('the world turns', groups)).toBeNull()
  })
})

describe('drawn', () => {
  const EVIL = '<img src=x onerror=1>'
  let draw: (part: ReactElement) => string
  let Fields: typeof import('../../src/window/panel/Fields').Fields
  let Messages: typeof import('../../src/window/panel/Editing').Editing
  let Question: typeof import('../../src/window/Question').Question
  let store: typeof import('../../src/window/edit-store').useEditStore
  let apply: ReturnType<typeof vi.fn<EditBridge['apply']>>

  beforeAll(async () => {
    apply = vi.fn<EditBridge['apply']>()
    Object.assign(globalThis, { window: { mechmesh: { edit: { apply } } as unknown as Bridge } })
    ;({ Fields } = await import('../../src/window/panel/Fields'))
    ;({ Editing: Messages } = await import('../../src/window/panel/Editing'))
    ;({ Question } = await import('../../src/window/Question'))
    ;({ useEditStore: store } = await import('../../src/window/edit-store'))
    draw = (part) => renderToStaticMarkup(part)
  })
  /** The server renderer draws the first state of a store, so the tests write there. */
  const put = (state: Partial<ReturnType<typeof store.getState>>) => Object.assign(store.getInitialState(), state)
  const fields = (kind: string, more: Partial<Field> = {}, v: Partial<Value> = {}, findings: Finding[] = []) => {
    put({ editable: true, values: valuesOf(ON, [value(['k'], 'now', 'project', v)]), library: libraryOf({ part: [field(['k'], kind, more)] }) })
    return draw(createElement(Fields, { on: ON, facts: [], findings, open: true }))
  }

  it('each kind has an input, and a kind that nobody knows is text', () => {
    const real = JSON.parse(readFileSync(resolve(__dirname, '../../prepared/library.json'), 'utf8')) as { ok: Library }
    const all = [...Object.values(real.ok.fields).flat(), ...[...real.ok.parts, ...real.ok.links].flatMap((p) => [...p.fields, ...('ports' in p ? p.ports.flatMap((x) => x.fields) : [])])]
    const kinds = new Set(all.map((f) => f.kind))
    expect(kinds.size).toBeGreaterThan(8)
    for (const kind of [...kinds, 'x-new']) {
      const html = fields(kind, { choices: kind === 'choice' ? ['now', 'then'] : [] })
      expect(html, kind).toMatch(/^.*<(input|select)/s)
      expect(html, kind).toMatch(kind === 'choice' || kind === 'switch' || kind === 'body' ? /<select/ : /<input[^>]*type="text"[^>]*value="now"/)
    }
  })
  it('a list still shows a value that is not in it', () => {
    expect(fields('choice', { choices: ['one'] })).toContain('<option value="now" selected="">now</option>')
  })
  it('says why a value cannot be set, which variants set it, and what is needed', () => {
    const html = fields('text', {}, { can_set: false, why_not: 'It follows', variants: [{ variant: 'bad', text: '9' }] })
    expect(html).not.toContain('<input')
    expect(html).toContain('It follows.')
    expect(html).toContain('The variant bad sets it to 9.')
    expect(fields('text', { needed: true }, { text: null, from: 'nobody' })).toContain('needed')
    expect(fields('text')).toContain('Back to not set')
    expect(fields('text', { needed: true })).not.toContain('Back to')
  })
  it('text from a file is never HTML', () => {
    const html = fields(EVIL, { help: EVIL, unit: EVIL, default: EVIL, choices: [EVIL] }, { text: EVIL, variants: [{ variant: EVIL, text: EVIL }] }, [
      { level: 'error', rule: 'r', text: `k: ${EVIL}`, file: null, line: null, variant: null, place: '', on: ON },
    ])
    expect(html).not.toContain('<img')
    expect(html.split('&lt;img').length).toBeGreaterThan(6)
  })
  it('every refusal of the samples is shown as text', () => {
    const folder = resolve(__dirname, '../../../proto/samples/m2/edit/answer/good')
    const refusals = readdirSync(folder).flatMap((file) => {
      const answer = JSON.parse(readFileSync(join(folder, file), 'utf8')) as { error?: Refusal }
      return answer.error ? [answer.error] : []
    })
    expect(refusals.length).toBeGreaterThan(14)
    const plain = (html: string) => html.replace(/<[^>]*>/g, '').replaceAll('&#x27;', "'").replaceAll('&quot;', '"').replaceAll('&amp;', '&')
    for (const refusal of refusals) {
      const asks = refusal.code === 'has-uses' || refusal.code === 'busy'
      put({ message: refusal.text, notes: [EVIL], question: asks ? { kind: refusal.code as 'busy', refusal, ops: [] } : null })
      const html = draw(createElement(Messages))
      expect(plain(html).split(refusal.text).length - 1, refusal.code).toBe(1) // once, also when it is a question
      expect(html).not.toContain('<img')
    }
  })
  it('news stays beside a question and is text; the person takes it away one by one', async () => {
    const news = { lost: ['2 further actions were not done.', EVIL], details: `C:/x ${EVIL}` }
    put({ message: 'It failed.', notes: [], question: null, ...news })
    const html = draw(createElement(Messages))
    expect(html).toContain('2 further actions were not done.')
    expect(html).toMatch(/It failed\.<\/p><details><summary>Details<\/summary><p[^>]*>C:\/x &lt;img/)
    expect(html).not.toContain('<img')
    put({ message: null, question: { kind: 'busy', refusal: { code: 'busy', text: 'busy', lock: 'x' }, ops: [] } })
    expect(draw(createElement(Messages))).toContain('2 further actions were not done.')
    const { seen } = await import('../../src/window/panel/panel-store')
    store.setState(news as never)
    seen(0)
    expect((store.getState() as unknown as typeof news).lost).toEqual([EVIL])
    put({ question: null, lost: undefined, details: undefined, closing: 2 } as never)
    expect(draw(createElement(Messages))).toContain('2 changes are still being saved. The window closes by itself.')
    put({ closing: undefined } as never)
    expect(draw(createElement(Messages))).toBe('') // a store without them
  })
  it('a removal names every use with its file and line; the lock has "No" as the usual button', () => {
    const uses = [
      { file: 'project.yaml', line: 31, text: 'the cable c ends at a.p', goes: true },
      { file: 'project.local.yaml', line: 4, text: EVIL, goes: false },
    ] as const
    put({ question: { kind: 'has-uses', refusal: { code: 'has-uses', text: 'a is used in 2 places', uses: [...uses] }, ops: [] } })
    const html = draw(createElement(Question))
    expect(html).toContain('project.yaml, line 31</span> the cable c ends at a.p')
    expect(html).toContain('project.local.yaml, line 4')
    expect(html).toContain('Change them yourself')
    expect(html).toContain('Undo brings these lines back only until you close the project or change the file outside the app.')
    expect(html).not.toContain('<img')
    put({ question: { kind: 'busy', refusal: { code: 'busy', text: 'busy', lock: 'x' }, ops: [] } })
    const lock = draw(createElement(Question))
    expect(lock).toContain('Another MechMesh may be writing this project. Remove the lock?')
    expect(lock).toMatch(/<button[^>]*autofocus=""[^>]*>No</)
  })
})
