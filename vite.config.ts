import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
  },
  build: { target: "es2023", chunkSizeWarningLimit: 900 },
  // Style sheets are empty in tests otherwise.
  test: { include: ["src/**/*.test.ts"], css: true },
});
