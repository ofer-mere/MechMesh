# Software from others in the app

Each licence below was read from the `package.json` of the installed package. Exact versions are in `package-lock.json`.
Rule: nothing under GPL, AGPL, LGPL or EPL is linked into our code. `elkjs` (EPL-2.0) is not used for that reason.

## Inside the app that people get

| Package | Licence | What for |
|---|---|---|
| react, react-dom, scheduler | MIT | the page |
| @xyflow/react, @xyflow/system | MIT | moving and zooming the map |
| react-compiler-runtime, classcat | MIT | needed by @xyflow/react |
| zustand | MIT | what is open and chosen |
| ajv | MIT | checking the form of the answer of the mechmesh program. The checks are made when the app is built; one small function of ajv is used when it runs |
| fast-deep-equal, json-schema-traverse, require-from-string | MIT | needed by ajv |
| fast-uri | BSD-3-Clause | needed by ajv |
| d3-color, d3-dispatch, d3-drag, d3-interpolate, d3-selection, d3-timer, d3-transition, d3-zoom | ISC | needed by @xyflow/system |
| d3-ease | BSD-3-Clause | needed by d3-transition |
| Electron | MIT | the window |

**Electron contains Chromium, Node.js and FFmpeg, which have their own licences.** FFmpeg is LGPL-2.1: Electron ships it as a separate library file, and our code does not use it. Whoever makes an installer must ship these two files from `node_modules/electron/dist` with it: `LICENSE` and `LICENSES.chromium.html`.

The archive for Linux ships them, and the licence texts of the other packages in this table (`scripts/make-archive.sh`). `react-compiler-runtime` brings no licence text, only the word MIT; the archive says so.

## Only for building and testing

Not part of the app that people get. All packages in `package-lock.json` that are not in the table above:

| Licence | Packages |
|---|---|
| MIT | vite, vitest, @vitejs/plugin-react, eslint, eslint-plugin-react-hooks, typescript-eslint, json-schema-to-typescript, the `@types` packages and what they need |
| Apache-2.0 | typescript, @playwright/test and its parts, parts of eslint |
| ISC, BSD-2-Clause, BSD-3-Clause, BlueOak-1.0.0 | small helpers of the tools above |
| PSF-2.0 | argparse |
| CC-BY-4.0 | caniuse-lite (a table of data) |
| MPL-2.0 | lightningcss, which vite uses to make the style sheet smaller. It runs as a tool; none of its code goes into the app |
