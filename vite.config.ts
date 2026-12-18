import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
export default defineConfig({
  plugins: [react()],
  publicDir: "graphics/web",
  clearScreen: false,
  build: { outDir: "web-dist", target: ["es2021", "safari14"] },
  server: {
    watch: { ignored: ["**/src-tauri/**", "**/.build/**", "**/dist/**"] },
  },
});
