#!/usr/bin/env node
// A stand-in for the mechmesh program, for the tests of the app. It takes the one call that the app may make,
// `view [--core <folder>] [--sources <folder>] <target>`, and answers from app/fixtures.
//
// A file stand-in.json in the target folder steers it: { "fixture": "team", "mode": "ok" }.
// With that file it also writes down how it was called, in stand-in-call.json beside it.
// Without it the answer is that of the fixture with the name of the folder.
//
// The modes: ok, slow (no answer), not-json, not-utf8, wrong-shape, other-version, extra-key,
// with-values, with-files, with-values-files, values-files-extra (one more member beside those two),
// huge (a very large answer), fail (exit code 2 and a sentence).
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { fileURLToPath } from 'node:url'

function stop(sentence) {
  process.stderr.write(`mechmesh: ${sentence}\n`)
  process.exitCode = 2
}

function answer(argv) {
  const [command, ...rest] = argv
  const targets = []
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === '--core' || rest[i] === '--sources') i++
    else targets.push(rest[i])
  }
  const [target] = targets
  if (command !== 'view' || targets.length !== 1 || target.startsWith('-')) return stop(`this call is not understood: ${JSON.stringify(argv)}`)
  if (!existsSync(target)) return stop(`there is nothing at ${target}`)

  const control = join(target, 'stand-in.json')
  let how = { fixture: basename(target), mode: 'ok' }
  if (existsSync(control)) {
    how = { ...how, ...JSON.parse(readFileSync(control, 'utf8')) }
    writeFileSync(join(target, 'stand-in-call.json'), JSON.stringify({ argv, cwd: process.cwd(), pid: process.pid }))
  }
  const read = (name) => JSON.parse(readFileSync(fileURLToPath(new URL(`../../fixtures/${how.fixture}/${name}.json`, import.meta.url)), 'utf8'))

  if (how.mode === 'slow') return void setTimeout(() => {}, 600_000)
  if (how.mode === 'fail') return stop('the core library was not found. This is the stand-in saying so.')
  if (how.mode === 'not-json') return void process.stdout.write('error[reading] this is a line of text, not an object\n')
  if (how.mode === 'not-utf8') return void process.stdout.write(Buffer.from([0x7b, 0x22, 0xff, 0xfe, 0x22, 0x7d]))
  if (how.mode === 'huge') {
    const piece = 'x'.repeat(1 << 16)
    process.stdout.on('error', () => process.exit(0)) // the app stops reading
    let left = 4096 // 256 MB, if nobody stops it
    const more = () => {
      while (left-- > 0) if (!process.stdout.write(piece)) return void process.stdout.once('drain', more)
    }
    return void more()
  }
  if (!existsSync(fileURLToPath(new URL(`../../fixtures/${how.fixture}/view.json`, import.meta.url)))) return stop(`the stand-in has no answer for “${how.fixture}”`)
  const both = { view: read('view'), findings: read('findings') }
  if (how.mode === 'wrong-shape') both.view.parts = 'many'
  if (how.mode === 'other-version') both.view.form = 'system-view-2'
  if (how.mode === 'extra-key') both.extra = true
  // Only the names count: the app does not look into these two yet.
  if (['with-values', 'with-values-files', 'values-files-extra'].includes(how.mode)) both.values = { form: 'values-1', things: [] }
  if (['with-files', 'with-values-files', 'values-files-extra'].includes(how.mode)) both.files = { form: 'files-1', files: {} }
  if (how.mode === 'values-files-extra') both.extra = true
  process.stdout.write(JSON.stringify(both) + '\n')
}

answer(process.argv.slice(2))
