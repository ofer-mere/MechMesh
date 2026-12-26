import hooks from 'eslint-plugin-react-hooks'
import { defineConfig } from 'eslint/config'
import tseslint from 'typescript-eslint'

export default defineConfig(
  { ignores: ['dist', 'node_modules', 'src/shared/*.gen.ts', 'src/shell/answer-check.*', 'tests/stand-in/**', 'eslint.config.mjs'] },
  ...tseslint.configs.strictTypeChecked,
  hooks.configs.flat['recommended-latest'],
  {
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname } },
    rules: {
      '@typescript-eslint/restrict-template-expressions': ['error', { allowNumber: true }],
      // Text from a project is never HTML, and nothing is made from text at run time.
      'no-restricted-syntax': ['error', { selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']", message: 'Text from a project is shown as text.' }],
      'no-eval': 'error',
    },
  },
  { files: ['scripts/*.mjs'], ...tseslint.configs.disableTypeChecked },
)
