import { resolve } from "node:path";
import { defineConfig } from "vite";

export default defineConfig({
  build: {
    outDir: "dist-gate",
    emptyOutDir: true,
    lib: {
      entry: resolve(__dirname, "src/gate_api.ts"),
      formats: ["es"],
      fileName: () => "generic-client.js",
    },
    rollupOptions: {
      output: {
        inlineDynamicImports: true,
      },
    },
  },
});
