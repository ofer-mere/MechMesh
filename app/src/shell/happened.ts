import type { Happening } from '../shared/run'

type Does = Happening['does']

/** What a change is about: two changes of one property follow each other. null: a note, which changes nothing. */
export function propertyOf(does: Does): string | null {
  const key = (...words: unknown[]) => JSON.stringify(words)
  if ('note' in does) return null
  if ('port' in does) return 'plug' in does.port.change ? key('plug', does.port.port) : key('port', does.port.port, does.port.change.value.key)
  if ('part' in does) return key('part', does.part.part, 'setting' in does.part.change ? does.part.change.setting.key : does.part.change.fault.key)
  if ('link' in does) {
    const { link, change } = does.link
    if (typeof change === 'string') return key('cut', link)
    if ('plug' in change) return key('plug', change.plug.port)
    if ('port_value' in change) return key('port', change.port_value.port, change.port_value.key)
    return 'set' in change ? key('link', link, change.set.key, change.set.from) : key('supply of a port', link, change.power.port)
  }
  // Off, on and "start again" are three: whether a part began anew is known only if the one before is known too.
  return 'restart' in does ? key('again', does.restart.part) : key('supply', does.power.part, does.power.on)
}

/**
 * At most `most` changes, in their order: first the newest of each property, then the newest of all. So a sign on the map
 * is not lost in a crowd of other changes. Only if more properties than `most` were changed, there are more.
 */
export function atMost(all: readonly Happening[], most: number): { kept: Happening[]; left: number } {
  if (all.length <= most) return { kept: [...all], left: 0 }
  const seen = new Set<string>()
  const keep = new Set<Happening>()
  for (const h of all.toReversed()) {
    const property = propertyOf(h.does)
    if (property === null || seen.has(property)) continue
    seen.add(property)
    keep.add(h)
  }
  for (let i = all.length - 1; i >= 0 && keep.size < most; i--) {
    const h = all[i]
    if (h) keep.add(h)
  }
  return { kept: all.filter((h) => keep.has(h)), left: all.length - keep.size }
}
