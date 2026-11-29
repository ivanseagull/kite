import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react()],
  // Tauri prints its own errors; clearing the screen hides them.
  clearScreen: false,
  server: {
    // The port is baked into tauri.conf.json, so it must not drift.
    port: 1420,
    strictPort: true,
    // Rust sources would otherwise trigger a pointless front-end reload.
    watch: { ignored: ['**/src-tauri/**'] },
  },
})
