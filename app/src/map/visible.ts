// The one way of a text from a file, from the program or from a run onto the screen.
//
// Some signs are not seen, but change what a person sees: they turn the order of the letters around, split a word, or
// end a line. With them a name or a sentence could say something else than what stands in the file. They are written
// out, for example [U+202E]. tests/unit/visible-text.test.ts finds a place in the window that forgets this.
declare const VISIBLE: unique symbol
/** A text that went through `visible`. */
export type Visible = string & { readonly [VISIBLE]: true }

/** Signs for the direction of writing, signs without a width, and line ends that no editor shows. */
const HIDDEN = /[\u061c\u200b-\u200f\u2028-\u202e\u2060\u2066-\u2069\ufeff]/g

const writtenOut = (c: string) => `[U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0')}]`

/** The text with each of these signs written out. Without a text there is still none. */
export const visible = <T extends string | null | undefined>(text: T) => (typeof text === 'string' ? text.replace(HIDDEN, writtenOut) : text) as Visible | Exclude<T, string>

/** Does it hold a sign that a person cannot see? An input keeps such a sign, because it holds the text itself. */
export const hidesSigns = (text: string) => visible(text) !== text
