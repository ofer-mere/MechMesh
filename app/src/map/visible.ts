// The one way of a text from a file, from the program or from a run onto the screen.
//
// Some signs are not seen, but change what a person sees: they turn the order of the letters around, split a word, or
// end a line. With them a name or a sentence could say something else than what stands in the file. They are written
// out, for example [U+202E]. tests/unit/visible-text.test.ts finds a place in the window that forgets this.
declare const VISIBLE: unique symbol
/** A text that went through `visible`. */
export type Visible = string & { readonly [VISIBLE]: true }

// What is hidden is decided by the kind of the sign, as Unicode lists it, and not by a list of our own.
//
// Written out: control signs (Cc), format signs (Cf), line and paragraph separators (Zl, Zp), numbers that no sign has
// (Cn), halves of signs (Cs), and all that Unicode calls "default ignorable", which adds fillers that look like nothing.
// Left alone, because a person sees them or needs them:
// - tab and line end, which the texts of the program hold;
// - format signs that are drawn, such as the Arabic sign for a year;
// - the joiners U+200C and U+200D between two letters of a script that writes with them, for example Arabic and Hindi.
//   Between Latin letters they do nothing that is seen, so there they are written out;
// - U+200D between two pictures and U+FE0F after one: a family is one picture made of several.
const SCRIPTS = ['Arabic', 'Syriac', 'Nko', 'Mongolian', 'Devanagari', 'Bengali', 'Gurmukhi', 'Gujarati', 'Oriya', 'Tamil', 'Telugu', 'Kannada', 'Malayalam', 'Sinhala', 'Khmer', 'Myanmar']
const LETTER = `[${SCRIPTS.map((s) => `\\p{Script=${s}}`).join('')}]`
const PICTURE = '\\p{Extended_Pictographic}'
const NEEDED = [
  `(?<=${LETTER}\\p{M}*)[\\u200c\\u200d](?=${LETTER})`,
  `(?<=${PICTURE}[\\ufe0f\\p{Emoji_Modifier}]?)\\u200d(?=${PICTURE})`,
  `(?<=${PICTURE})\\ufe0f`,
  '(?<=[0-9#*])\\ufe0f(?=\\u20e3)',
  '[\\t\\n]',
  '\\r(?=\\n)',
  '[\\u0600-\\u0605\\u06dd\\u070f\\u0890\\u0891\\u08e2\\u{110bd}\\u{110cd}]', // drawn around or under the numbers after them
].join('|')
const HIDDEN = new RegExp(`(?!${NEEDED})[\\p{Cc}\\p{Cf}\\p{Zl}\\p{Zp}\\p{Cn}\\p{Cs}\\p{Default_Ignorable_Code_Point}]`, 'gu')

const writtenOut = (c: string) => `[U+${(c.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}]`

/** The text with each of these signs written out. Without a text there is still none. */
export const visible = <T extends string | null | undefined>(text: T) => (typeof text === 'string' ? text.replace(HIDDEN, writtenOut) : text) as Visible | Exclude<T, string>

/** Does it hold a sign that a person cannot see? An input keeps such a sign, because it holds the text itself. */
export const hidesSigns = (text: string) => visible(text) !== text
