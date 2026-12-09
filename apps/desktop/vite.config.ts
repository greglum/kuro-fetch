import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  build: {
    // Half-bounce hygiene: keep embedded frontendDist compact (no sourcemaps inside binary).
    sourcemap: false,
    target: ['es2022', 'safari16'],
  },
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
  },
})
