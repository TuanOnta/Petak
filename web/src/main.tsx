import '@fontsource-variable/red-hat-display';
import './styles/tokens.css';
import './styles/base.css';
import { QueryClientProvider } from '@tanstack/react-query';
import { RouterProvider } from '@tanstack/react-router';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { client } from './api/queries';
import { fontReady } from './city/view/measure';
import { router } from './router';
import { watchHands } from './ui/motion';

watchHands();
// Labels are measured with the real font, so the first map waits for it.
await fontReady;

const root = createRoot(document.getElementById('root') ?? document.body.appendChild(document.createElement('div')));
if (import.meta.env.DEV && window.location.pathname === '/lab') {
  const { Lab } = await import('./pages/lab/Lab');
  root.render(<Lab />);
} else {
  root.render(
    <StrictMode>
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </StrictMode>,
  );
}
