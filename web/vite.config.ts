import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    // The test page shows the demo company, which lives next to this folder.
    fs: { allow: ['..'] },
    // The server compares the origin of a request with its own address, so both must stay the same.
    proxy: { '/api': { target: `http://${process.env.PETAK_LISTEN ?? '127.0.0.1:8080'}`, changeOrigin: false } },
  },
  build: { target: 'es2023', assetsInlineLimit: 0, chunkSizeWarningLimit: 900 },
  worker: { format: 'es' },
  test: { include: ['src/**/*.test.ts'], environment: 'node' },
});
