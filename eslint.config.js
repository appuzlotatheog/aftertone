import tseslint from 'typescript-eslint';
export default [
  { ignores: ['dist/**', 'src-tauri/**'] },
  ...tseslint.configs.recommended,
];
