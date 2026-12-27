import { describe, expect, it } from 'vitest'
import { LARGE, pack, unpack, type Answer } from '../../src/shared/source'

describe('an answer on its way to the page', () => {
  it('goes as one text when it is large, and comes out the same', () => {
    const small: Answer<unknown> = { ok: { a: [1, null, 'x'] } }
    expect(pack(small)).toBe(small)
    const large: Answer<unknown> = { ok: { a: 'x'.repeat(LARGE), b: [1, null, '\u2028"<'] } }
    const packed = pack(large)
    expect(Object.keys(packed)).toEqual(['packed'])
    expect(unpack(packed)).toEqual(large)
    expect(unpack(small)).toBe(small)
  })
})
