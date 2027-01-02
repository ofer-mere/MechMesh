import type { Report } from '../../shared/control.gen'

type Labels = Report['realism']['parts']

/** One thing that is not modelled, and everything of which the report says it. */
export interface NotModelled {
  what: string
  of: { kind: 'part' | 'link'; path: string }[]
}

/** The same lists, turned around: each sentence once, with its parts and links. Nothing is left out and nothing is added. */
export function notModelled({ parts, links }: Report['realism']): NotModelled[] {
  const all = new Map<string, NotModelled['of']>()
  const take = (kind: 'part' | 'link', labels: Labels) => {
    for (const [path, { not_modelled }] of Object.entries(labels)) {
      for (const what of new Set(not_modelled)) {
        const of = all.get(what) ?? []
        of.push({ kind, path })
        all.set(what, of)
      }
    }
  }
  take('part', parts)
  take('link', links)
  return [...all].map(([what, of]) => ({ what, of }))
}

/** The label of a thing as text: one word, or each side with its word. A word that the page has never seen is shown like any other. */
export const labelWords = (modelled: Labels[string]['modelled']) => (typeof modelled === 'string' ? modelled : Object.entries(modelled).map(([side, word]) => `${side}: ${word}`).join(', '))

/** An event in the words of the project file: cut: can, for: 2s */
export const writtenWords = (written: Report['events'][number]['written']) => Object.entries(written).map(([k, v]) => `${k}: ${String(v)}`).join(', ')
