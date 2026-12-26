import type { Trust } from '../shared/control.gen'

/** What the question may hold, so that all of it fits on a screen. Nobody may say yes to a list that is cut off. */
const MOST = { starts: 12, letters: 2_000 }

/** Signs that could hide or move text in the dialog are written out: line ends, control signs, signs for the direction. */
const plain = (text: string) => text.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, (c) => `\\u{${(c.codePointAt(0) ?? 0).toString(16)}}`)

export interface Question {
  message: string
  detail: string
}

/** The question before code of a project runs for the first time. Throws if the list is too long to be read. */
export function trustQuestion({ folder, starts }: Trust): Question {
  const lines = [
    `Project folder: ${plain(folder)}`,
    '',
    'It will start:',
    ...starts.flatMap((s) => [`  ${plain(s.launch)}`, `    in the folder ${plain(s.folder)}`, `    with the program ${plain(s.interpreter)}`]),
    '',
    'This code runs with your rights. MechMesh does not fence it in yet. Run it only if you trust the people who wrote it.',
  ]
  const detail = lines.join('\n')
  if (starts.length > MOST.starts || detail.length > MOST.letters)
    throw new Error(`This project starts ${starts.length} programs of its own. That list is too long for a question in this window. Read it on the command line with “mechmesh trust” and the folder of the project, and then press Run again.`)
  return { message: 'This project starts code of its own', detail }
}
