import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const target = process.env.SPECULOS_SERVER ?? 'http://127.0.0.1:4321';

export default defineConfig({
  plugins: [react()],
  build: { chunkSizeWarningLimit: 2500 },
  server: {
    port: 5173,
    proxy: { '/api': { target, ws: true, changeOrigin: true } },
  },
});
