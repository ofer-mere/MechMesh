// Text from a file or from the program can hold signs that are not seen but change what a person sees. `visible` writes
// them out. This test reads the source of the window with the TypeScript compiler, which knows the type of every
// expression, and finds each place that puts a text on the screen without `visible`.
import { existsSync } from 'node:fs'
import { relative, resolve } from 'node:path'
import ts from 'typescript'
import { describe, expect, it } from 'vitest'
import { hidesSigns, visible } from '../../src/map/visible'

const APP = resolve(__dirname, '../..')

/** What a person reads or hears of an element, beside the text in it. */
const VISIBLE = /^(title|placeholder|alt|label|ariaLabel|aria-(label|valuetext|description|roledescription|placeholder))$/
/** Ways around React. The window needs none of them for text. */
const AROUND = /^(innerHTML|outerHTML|innerText|textContent|insertAdjacentHTML|insertAdjacentText|dangerouslySetInnerHTML|createTextNode|setHTMLUnsafe)$/

const config = ts.parseJsonConfigFileContent(ts.readConfigFile(resolve(APP, 'tsconfig.json'), (f) => ts.sys.readFile(f)).config, ts.sys, APP)

/** The places of these files that show a text which did not go through `visible`. `extra`: a file that is not on the disk. */
function forgotten(files: string[], extra: Record<string, string> = {}): string[] {
  const host = ts.createCompilerHost(config.options)
  const disk = ts.createCompilerHost(config.options)
  const own = new Map(Object.entries(extra).map(([name, text]) => [resolve(APP, name).replaceAll('\\', '/'), text]))
  host.fileExists = (f) => own.has(f) || disk.fileExists(f)
  host.getSourceFile = (f, language, ...more) => {
    const text = own.get(f.replaceAll('\\', '/'))
    return text === undefined ? disk.getSourceFile(f, language, ...more) : ts.createSourceFile(f, text, language, true, ts.ScriptKind.TSX)
  }
  const roots = [...files, ...own.keys()]
  const program = ts.createProgram(roots, { ...config.options, noEmit: true }, host)
  const types = program.getTypeChecker()
  const hits: string[] = []

  /** A text of which nobody knows the letters: no fixed word of the source, and not marked by `visible`. */
  const isOpenText = (type: ts.Type): boolean => {
    if (types.typeToString(type) === 'ReactNode') return false // built elsewhere, and looked at there
    if (type.isUnion()) return type.types.some(isOpenText)
    if (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.String | ts.TypeFlags.TemplateLiteral)) return true
    if (types.isArrayType(type)) return types.getTypeArguments(type as ts.TypeReference).some(isOpenText)
    return false
  }
  /** Number.toLocaleString and the like write only numbers and times. */
  const isNumber = (n: ts.Expression) =>
    ts.isCallExpression(n) && ts.isPropertyAccessExpression(n.expression) && ['number', 'Date'].includes(types.typeToString(types.getTypeAtLocation(n.expression.expression)))

  const look = (n: ts.Expression): void => {
    if (ts.isParenthesizedExpression(n) || ts.isNonNullExpression(n) || ts.isAsExpression(n)) look(n.expression)
    else if (ts.isConditionalExpression(n)) [n.whenTrue, n.whenFalse].forEach(look)
    else if (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) look(n.right)
    else if (ts.isBinaryExpression(n) && [ts.SyntaxKind.BarBarToken, ts.SyntaxKind.QuestionQuestionToken, ts.SyntaxKind.PlusToken].includes(n.operatorToken.kind)) [n.left, n.right].forEach(look)
    else if (ts.isTemplateExpression(n)) n.templateSpans.forEach((s) => { look(s.expression) })
    else if (ts.isStringLiteralLike(n) || isNumber(n)) return
    else if (isOpenText(types.getTypeAtLocation(n))) {
      const file = n.getSourceFile()
      hits.push(`${relative(APP, file.fileName).replaceAll('\\', '/')}:${file.getLineAndCharacterOfPosition(n.getStart()).line + 1} ${n.getText()}`)
    }
  }
  const isComponent = (n: ts.Node) => {
    const name = ts.isFunctionDeclaration(n) || ts.isFunctionExpression(n) ? n.name : ts.isArrowFunction(n) && ts.isVariableDeclaration(n.parent) ? n.parent.name : undefined
    return name !== undefined && /^[A-Z]/.test(name.getText())
  }
  const walk = (n: ts.Node, component: boolean): void => {
    if (ts.isFunctionLike(n)) {
      component = isComponent(n)
      if (component && ts.isArrowFunction(n) && !ts.isBlock(n.body)) look(n.body)
    }
    if (ts.isJsxExpression(n) && n.expression && !ts.isJsxAttribute(n.parent)) look(n.expression)
    else if (ts.isJsxAttribute(n) && VISIBLE.test(n.name.getText()) && n.initializer && ts.isJsxExpression(n.initializer) && n.initializer.expression) look(n.initializer.expression)
    else if (ts.isPropertyAssignment(n) && n.name.getText() === 'ariaLabel') look(n.initializer)
    else if (component && ts.isReturnStatement(n) && n.expression) look(n.expression)
    else if (ts.isIdentifier(n) && AROUND.test(n.text)) hits.push(`${relative(APP, n.getSourceFile().fileName).replaceAll('\\', '/')} ${n.text}`)
    ts.forEachChild(n, (child) => { walk(child, component) })
  }
  for (const f of roots) {
    const source = program.getSourceFile(f)
    if (!source) throw new Error(`${f} was not read`)
    walk(source, false)
  }
  return hits
}

describe('signs that change what a person sees are written out', () => {
  it('decides by the kind of a sign, and not by a list', () => {
    const written = (code: number) => `[U+${code.toString(16).toUpperCase().padStart(4, '0')}]`
    // control, soft hyphen, joiner of nothing, fillers, invisible operators, tags, and a number that no sign has
    for (const code of [0x01, 0x1b, 0x7f, 0x9f, 0xad, 0x34f, 0x115f, 0x1160, 0x180e, 0x2061, 0x2064, 0x206a, 0x3164, 0xffa0, 0x378, 0xe0001, 0xe0041, 0xe01ef]) expect(visible(`a${String.fromCodePoint(code)}b`)).toBe(`a${written(code)}b`)
    expect(visible('a\rb')).toBe('a[U+000D]b')
    expect(visible('a\ud800b')).toBe('a[U+D800]b')
  })

  it('leaves the joiners that a script or a picture needs, and writes them out anywhere else', () => {
    const persian = '\u0645\u06cc\u200c\u062e\u0648\u0627\u0647\u0645' // "I want", with a non-joiner in the word
    const hindi = '\u0915\u094d\u200d\u0937 \u0930\u094d\u200c\u0926' // a half letter with a joiner, and a sign kept apart
    const family = '\u{1f468}\u200d\u{1f469}\u200d\u{1f467}'
    const more = '\u{1f44d}\u{1f3fd} \u2764\ufe0f\u200d\u{1f525} 1\ufe0f\u20e3 \u{1f9d1}\u{1f3fd}\u200d\u{1f680}'
    const line = 'one\r\ntwo\tthree'
    for (const text of [persian, hindi, family, more, line, '\u0600\u0661']) expect(visible(text)).toBe(text)
    expect(visible('gps\u200c1')).toBe('gps[U+200C]1')
    expect(visible('g\u200dps')).toBe('g[U+200D]ps')
    expect(visible('\u200c\u0645')).toBe('[U+200C]\u0645')
    expect(visible('\u0645\u200d')).toBe('\u0645[U+200D]')
    expect(visible('a\ufe0f')).toBe('a[U+FE0F]')
  })

  it('each of them, and nothing else', () => {
    const codes = [0x61c, 0x200b, 0x200c, 0x200d, 0x200e, 0x200f, 0x2028, 0x2029, 0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2060, 0x2066, 0x2067, 0x2068, 0x2069, 0xfeff]
    for (const c of codes) expect(visible(`a${String.fromCharCode(c)}b`)).toBe(`a[U+${c.toString(16).toUpperCase().padStart(4, '0')}]b`)
    const usual = 'Grüße, 日本語, עברית, 5\u202f°C, a\nb <b> …'
    expect(visible(usual)).toBe(usual)
    expect([hidesSigns(usual), hidesSigns('a\u202eb')]).toEqual([false, true])
  })

  it('the search finds a place that forgets it', () => {
    const made = (body: string) =>
      forgotten([], {
        'src/window/made.tsx': `import { visible } from '../map/visible'
interface T { name: string; summary: string | null; kind: 'a' | 'b'; n: number; list: string[] }
const word = (t: T) => t.name
export function Made({ t, children }: { t: T; children: React.ReactNode }) { ${body} }`,
      }).map((h) => h.slice(h.indexOf(' ') + 1))
    expect(made('return <p title={visible(t.name)}>{visible(t.name)} {t.kind} {t.n.toLocaleString()} {children} {`${t.n} x`}</p>')).toEqual([])
    expect(made('return <p>{t.name}</p>')).toEqual(['t.name'])
    expect(made('return <p>{t.summary !== null && <b>{t.summary}</b>}</p>')).toEqual(['t.summary'])
    expect(made('return <p title={`Go to ${t.name}`} />')).toEqual(['t.name'])
    expect(made('return <p>{t.n > 1 ? word(t) : "one"}{t.list.join(", ")}{t.list}</p>')).toEqual(['word(t)', 't.list.join(", ")', 't.list'])
    expect(made('return <>{t.list.map((x) => <i key={x}>{x}</i>)}</>')).toEqual(['x'])
    expect(made('return t.name')).toEqual(['t.name'])
    expect(made('return <p ref={(e) => { if (e) e.textContent = t.name }} />')).toEqual(['textContent'])
  }, 60_000)

  it('the source of the window', () => {
    const files = config.fileNames.filter((f) => /\/src\/window\/.*\.tsx?$/.test(f))
    expect(files.length).toBeGreaterThan(20)
    expect(files.every((f) => existsSync(f))).toBe(true)
    expect(forgotten(files)).toEqual([])
  }, 60_000)
})
