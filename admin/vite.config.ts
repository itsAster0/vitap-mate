import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: "convex", test: /node_modules[\\/]convex[\\/]/ },
            { name: "ui-sdk", test: /node_modules[\\/]@ui-sdk[\\/]/ },
          ],
        },
      },
    },
  },
});
