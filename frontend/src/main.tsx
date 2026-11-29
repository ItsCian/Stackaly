import { createRouter, RouterProvider } from '@tanstack/react-router';
import { StrictMode } from 'react';
import ReactDOM from 'react-dom/client';
import './index.css';
import { setUnauthorizedHandler } from './lib/api/client';

import { routeTree } from './routeTree.gen';

const router = createRouter({ routeTree });

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}

// An API call got 401 while the user was using the app: the session died
// (30 min idle, logged out in another tab…). Send them to the login
// screen, remembering where they were so they land back there after.
setUnauthorizedHandler(() => {
  const { pathname, href } = router.state.location;
  // Already there (or several calls failed at once): nothing to do
  if (pathname === '/login') return;
  void router.navigate({
    to: '/login',
    search: { redirect: href, reason: 'expired' },
  });
});

const rootElement = document.getElementById('root');

if (!rootElement) {
  throw new Error('Root element #root not found in index.html');
}

if (!rootElement.innerHTML) {
  const root = ReactDOM.createRoot(rootElement);
  root.render(
    <StrictMode>
      <RouterProvider router={router} />
    </StrictMode>,
  );
}
