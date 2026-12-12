import js from "@eslint/js";
import vue from "eslint-plugin-vue";
import solid from "eslint-plugin-solid/configs/typescript";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: [
      "**/dist/**",
      "**/node_modules/**",
      "playwright-report/**",
      "test-results/**",
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...vue.configs["flat/essential"],
  {
    files: ["apps/desktop-workbench/vue/**/*.vue"],
    languageOptions: {
      parserOptions: { parser: tseslint.parser },
      globals: globals.browser,
    },
    rules: { "vue/no-v-html": "error" },
  },
  {
    files: ["packages/contract-client/src/**/*.ts"],
    languageOptions: {
      globals: {
        ...globals.es2023,
      },
    },
  },
  {
    files: ["apps/desktop-workbench/src/**/*.{ts,tsx}"],
    ...solid,
    languageOptions: {
      ...solid.languageOptions,
      globals: {
        ...globals.browser,
      },
    },
    rules: {
      ...solid.rules,
      "solid/reactivity": "error",
      "solid/no-destructure": "error",
      "solid/prefer-for": "error",
      "solid/no-innerhtml": "error",
    },
  },
);
