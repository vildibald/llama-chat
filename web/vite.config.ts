import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defaultAllowedOrigins, defineConfig } from "vite";

// The backend of `make run-dev`.
const backend = "http://127.0.0.1:8070";

export default defineConfig({
  plugins: [svelte()],
  build: {
    // The content security policy of the backend does not allow data: URLs.
    assetsInlineLimit: 0,
    // The library for slides, which is only loaded for them.
    chunkSizeWarningLimit: 1500,
    rolldownOptions: {
      // The second one is the frame of previews.
      input: ["index.html", "preview.html"],
    },
  },
  server: {
    // The frame of previews has no origin.
    cors: { origin: [defaultAllowedOrigins, "null"] },
    proxy: { "/api": backend, "/auth": backend, "/healthz": backend },
  },
});
