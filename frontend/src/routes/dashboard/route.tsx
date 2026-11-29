import { createFileRoute, Outlet, redirect } from '@tanstack/react-router';
import { LanguageSwitcher } from '@/components/language-switcher';
import { AppSidebar } from '@/components/sidebar/app-sidebar';
import { Separator } from '@/components/ui/separator';
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from '@/components/ui/sidebar';
import { errorMessage } from '@/lib/api/errors';
import { fetchSession } from '@/lib/auth/session';

// route.tsx inside a folder = the layout for every page in that folder.
// /dashboard, and later /dashboard/reconciliation, /dashboard/settings…
// all render inside <Outlet /> below, with the sidebar around them.
export const Route = createFileRoute('/dashboard')({
  // Route guard (US-02). beforeLoad runs before ANY page of this folder
  // renders, and again on every navigation inside it, so a session that
  // expired while the tab sat idle is caught on the next click.
  beforeLoad: async ({ location, cause }) => {
    const result = await fetchSession();

    if (result.ok) {
      // Whatever is returned here is merged into the route context:
      // child pages can read it with Route.useRouteContext()
      return { session: result.data };
    }

    // unauthorized: no session or an expired one.
    // forbidden: the session exists but the account was disabled.
    // Either way, the user has to log in (again).
    if (
      result.error.code === 'unauthorized' ||
      result.error.code === 'forbidden'
    ) {
      throw redirect({
        to: '/login',
        search: {
          // location.href = path + query, e.g. "/dashboard/history?day=…"
          redirect: location.href,
          // 'stay' = moving between dashboard pages: they WERE logged in,
          // so the session expired. 'enter' = arriving from outside
          // (typed URL, bookmark): maybe they never logged in.
          reason: cause === 'stay' ? 'expired' : 'required',
        },
      });
    }

    // Server down, network error…: we can't tell if they're logged in.
    // Sending them to the login form would be wrong (it would fail too),
    // so show the router's error screen with the reason instead.
    throw new Error(errorMessage(result.error.code));
  },
  component: DashboardLayout,
});

function DashboardLayout() {
  return (
    // SidebarProvider holds the open/collapsed state and the keyboard
    // shortcut (Cmd/Ctrl+B). Everything using the sidebar must be inside it.
    <SidebarProvider>
      {/* Desktop: fixed on the left, collapses to icons.
          Phone: hidden, opens as a drawer via SidebarTrigger */}
      <AppSidebar />

      {/* SidebarInset = the main area next to the sidebar */}
      <SidebarInset>
        <header className="flex h-16 shrink-0 items-center gap-2 border-b px-4">
          {/* -ml-1 lines the icon up optically with the content below */}
          <SidebarTrigger className="-ml-1" />
          <Separator
            orientation="vertical"
            className="mr-2 data-[orientation=vertical]:h-4"
          />
          <span className="font-medium">Tableau de bord</span>
          <div className="ml-auto">
            <LanguageSwitcher />
          </div>
        </header>

        {/* The current page (e.g. dashboard/index.tsx) renders here */}
        <div className="flex flex-1 flex-col gap-4 p-4 md:p-6">
          <Outlet />
        </div>
      </SidebarInset>
    </SidebarProvider>
  );
}
