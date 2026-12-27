import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

// The backend of `make run-dev`.
const backend = "http://127.0.0.1:8070";

export default defineConfig({
  plugins: [svelte()],
  build: {
    // The content security policy of the backend does not allow data: URLs.
    assetsInlineLimit: 0,
  },
  server: {
    proxy: { "/api": backend, "/auth": backend, "/healthz": backend },
  },
});
