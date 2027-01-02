import globals from 'globals'
import eslint from '@eslint/js'
import tseslint from 'typescript-eslint'
import pluginVue from 'eslint-plugin-vue'
import stylistic from '@stylistic/eslint-plugin'

export default tseslint.config(
  eslint.configs.recommended,
  ...tseslint.configs.recommended,
  ...pluginVue.configs['flat/recommended'],
  {
    files: ['**/*.ts', '**/*.vue'],
    languageOptions: {
      globals: {
        ...globals.browser,
        ...globals.node,
        ...globals.es2021,
        __COMMIT_HASH__: 'readonly',
        __COMMIT_DATE__: 'readonly',
        __BUILD_TIME__: 'readonly',
        __BUILD_TYPE__: 'readonly',
      },
      parserOptions: {
        parser: tseslint.parser,
        ecmaVersion: 'latest',
        sourceType: 'module',
      },
    },
    plugins: {
      '@stylistic': stylistic,
    },
    rules: {
      indent: ['warn', 2],
      semi: ['error', 'never'],
      //'no-unused-vars': 'warn',
      '@typescript-eslint/no-unused-vars': 'warn',
      'vue/attributes-order': 'off',
      'no-multi-spaces': 'off',
      'vue/no-multi-spaces': 'off',
      'vue/html-closing-bracket-spacing': ['warn', {
        'startTag': 'never',
        'endTag': 'never',
        'selfClosingTag': 'never',
      }],
      // Adjust this in the rules block:
      '@stylistic/comma-dangle': ['warn', {
        'arrays': 'always-multiline',
        'objects': 'always-multiline',
        'imports': 'always-multiline',
        'exports': 'always-multiline',
        'functions': 'ignore'
      }],
      'vue/max-attributes-per-line': 'off',
      'vue/html-self-closing': ['warn', {
        'html': {
          'void': 'always',
          'normal': 'always',
          'component': 'always',
        },
      }],
      'vue/html-closing-bracket-newline': ['warn', {
        'singleline': 'never',
        'multiline': 'never',
        'selfClosingTag': {
          'singleline': 'never',
          'multiline': 'always',
        }
      }],
      'vue/first-attribute-linebreak': ['warn', {
        'singleline': 'ignore',
        'multiline': 'ignore',
      }],
      'vue/singleline-html-element-content-newline': ['warn', {
        'ignoreWhenNoAttributes': true,
        'ignores': ['pre', 'textarea', 'p', 'span', 'a', 'label', 'button', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'RouterLink']
      }],
      'vue/html-indent': ['warn', 2, {
        'attribute': 1,
        'baseIndent': 1,
        'closeBracket': 0,
        'alignAttributesVertically': false,
      }],
    },
  },
  {
    // Settings for Vue files
    files: ['**/*.vue'],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
      },
    },
  },
  {
    ignores: ['**/dist/**', '**/dev-dist/**', '**/.pnpm-store/**', '**/node_modules/**'],
  }
);
