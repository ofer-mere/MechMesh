# Cases for the text editor

One folder per case. `tests/edit_cases.rs` runs them all. The cases were written from the design of
milestone 2 (parts 2.1 to 2.3) before the editor existed.

| File | Holds |
|---|---|
| `before.yaml` | The text before the edit |
| `changes.json` | The changes of one call of `edit` |
| `after.yaml` or `refused.txt` | The text after the edit, or the refusal. Only the first line of `refused.txt` is compared: `cannot-edit-here`, `unreadable` or `no-such-place` |
| `comments.txt` | Optional. `gone <line> <the comment from its `#` to the end of the line>` and `left <line>`. Lines count in the text before the edit. Without the file, both lists must be empty |
| `form.txt` | Optional. Line ends and byte order mark, which Git could change if they were stored |

The name of a folder begins with its row in the table of design 2.3. `22-` covers a row of the table in
2.2, `23-NN` point NN of the lead's decisions on the places where the table was silent, `order-` the order of changes, `x-` paths that are not there.

## changes.json

```json
{"order": ["format", "kind", "..."],
 "changes": [
   {"put": ["components", "gps", "body"], "value": "robot"},
   {"append": ["links", "n", "ports"], "value": "c.can"},
   {"remove": ["links", "n", "ports", 2]},
   {"rename": ["components", "gps"], "name": "front_gps"}
 ],
 "covers": ["put-value"],
 "takes": ["5Hz"]}
```

- A path is a list: a text is a key, a number is a place in a list, counted from 0.
- A `value` is JSON. A JSON text is a text of the file, a JSON number is a number.
- `order` is optional: without it, the order of `properties` in `project.schema.json` is used.
- `covers` names rows of the table in 2.2: `put-value`, `new-entry`, `first-entry`, `rename`,
  `remove-block`, `remove-last-of-block`, `remove-inline`, `remove-only`, `remove-own-line`, `remove-dash`.
- `splices` is optional: every splice as `[at, old, new]`, compared in this order.
- `takes` is optional: the `old` of every splice that takes something away, in any order.
  A `\n` in it stands for the line end of the file.

## form.txt

One word or rule per line: `crlf`, `cr`, `bom`, `no-final-line-end`, or `before-ends` and `after-ends`
followed by `lf`, `crlf` or `cr` once for each line of that file.
