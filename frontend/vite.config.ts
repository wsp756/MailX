import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import { readFileSync } from "node:fs";

const configDirectory = dirname(fileURLToPath(import.meta.url));
// The root package.json is the workspace version source.
const appVersion = JSON.parse(readFileSync(resolve(configDirectory, "../package.json"), "utf8")).version;

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: { __APP_VERSION__: JSON.stringify(appVersion) },
  server: {
    // Prepare this lazy module on dev-server startup, before the first composer
    // asks for it. Production keeps the editor in its own dynamically loaded chunk.
    warmup: { clientFiles: ['./src/features/composer/mail-body-editor.tsx'] },
  },
  resolve: {
    // Vite 8 / Rolldown can resolve react (CJS) through both ESM and CJS
    // require paths, bundling two React instances into separate chunks.
    // react-i18next hooks then read a null dispatcher and crash on
    // `useContext`. Dedupe keeps a single React instance for the app.
    dedupe: ["react", "react-dom", "react-i18next", "i18next"],
    alias: {
      "@": resolve(configDirectory, "./src"),
    },
  },
});
