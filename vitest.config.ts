import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  // The svelte plugin compiles runes in *.svelte.ts (the chat controller).
  plugins: [svelte()],
  test: { include: ['src/**/*.test.ts'], environment: 'node' },
});
