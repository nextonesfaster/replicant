import { defineConfig } from "vite";

export default defineConfig({
  // Relative asset URLs, so the site works under any GitHub Pages path.
  base: "./",
  worker: { format: "es" },
  build: { target: "es2022" },
});
