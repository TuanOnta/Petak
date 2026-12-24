// Which address shows which page.

import { useQuery } from '@tanstack/react-query';
import { createRootRoute, createRoute, createRouter, Link, Outlet, redirect } from '@tanstack/react-router';
import { queries } from './api/queries';
import { Calls } from './pages/calls/Calls';
import { Changes } from './pages/changes/Changes';
import { City } from './pages/city/City';
import { Home } from './pages/home/Home';
import { Bots } from './pages/manage/Bots';
import { Flows } from './pages/manage/Flows';
import { Manage } from './pages/manage/Manage';
import { Missing } from './pages/manage/Missing';
import { Account, History, People } from './pages/manage/People';
import { Rules } from './pages/manage/Rules';
import { Sources } from './pages/manage/Sources';
import { ManageTeams } from './pages/manage/Teams';
import { Groups, Teams } from './pages/members/Lists';
import { Members } from './pages/members/Members';
import { NoOwner } from './pages/owners/NoOwner';
import { Routes } from './pages/routes/Routes';
import { Scan, Setup } from './pages/setup/Setup';
import { TeamSetup } from './pages/setup/TeamSetup';
import { readAddress, texts, writeAddress } from './pages/shared/address';
import { Open } from './pages/shared/Open';
import { Shell } from './pages/shared/Shell';
import { SignIn } from './pages/signin/SignIn';
import { Team } from './pages/team/Team';
import { WeakSpots } from './pages/weak/WeakSpots';
import { WhatIf } from './pages/whatif/WhatIf';
import { Failure, Loading, ui } from './ui/parts';

/** Nobody sees a page before we know who they are. */
const Gate = () => {
  const session = useQuery(queries.session());
  if (session.isPending) return <Loading what="Opening petak" />;
  if (session.isError) return <Failure error={session.error} retry={() => void session.refetch()} />;
  return session.data.user ? <Outlet /> : <SignIn hasAccounts={session.data.hasAccounts} />;
};

const NotFound = () => (
  <div className={ui.state}>
    <h2>There is no such page</h2>
    <p className={ui.lead}>The address may be old, or a part of it is missing.</p>
    <Link to="/" className={ui.main}>
      Go home
    </Link>
  </div>
);

const root = createRootRoute({ component: Gate, notFoundComponent: NotFound });
const shell = createRoute({ getParentRoute: () => root, id: 'shell', component: Shell, notFoundComponent: NotFound });
const inShell = { getParentRoute: () => shell };

const home = createRoute({ ...inShell, path: '/', component: Home, validateSearch: texts('q') });
const open = createRoute({ ...inShell, path: '/open', component: Open, validateSearch: texts('q') });
const city = createRoute({ ...inShell, path: '/city', component: City, validateSearch: texts('team', 'as') });
const teams = createRoute({ ...inShell, path: '/teams', component: Teams });
const team = createRoute({
  ...inShell,
  path: '/teams/$team',
  component: Team,
  validateSearch: texts('asset', 'part', 'as'),
});
const groups = createRoute({
  ...inShell,
  path: '/teams/$team/groups',
  component: Groups,
  validateSearch: texts('q', 'cursor'),
});
const members = createRoute({
  ...inShell,
  path: '/assets/$asset/members',
  component: Members,
  validateSearch: texts('q', 'missing', 'cursor', 'team'),
});
const routes = createRoute({
  ...inShell,
  path: '/routes',
  component: Routes,
  validateSearch: texts('from', 'to', 'pick'),
});
const noOwner = createRoute({
  ...inShell,
  path: '/no-owner',
  component: NoOwner,
  validateSearch: texts('q', 'all', 'cursor'),
});
const changes = createRoute({
  ...inShell,
  path: '/changes',
  component: Changes,
  validateSearch: texts('q', 'team', 'day', 'cursor'),
});
const weakSpots = createRoute({
  ...inShell,
  path: '/weak-spots',
  component: WeakSpots,
  validateSearch: texts('team', 'cursor'),
});
const calls = createRoute({ ...inShell, path: '/calls', component: Calls, validateSearch: texts('team', 'cursor') });
const whatIf = createRoute({ ...inShell, path: '/what-if', component: WhatIf, validateSearch: texts('fail', 'as') });
const setup = createRoute({ ...inShell, path: '/setup', component: Setup, validateSearch: texts('kind', 'source') });
const scan = createRoute({ ...inShell, path: '/setup/scan', component: Scan, validateSearch: texts('source') });
const setupTeams = createRoute({ ...inShell, path: '/setup/teams', component: TeamSetup });

const manage = createRoute({ ...inShell, path: '/manage', component: Manage });
const inManage = { getParentRoute: () => manage };
const manageHome = createRoute({
  ...inManage,
  path: '/',
  beforeLoad: () => {
    throw redirect({ to: '/manage/sources' });
  },
});
const sources = createRoute({ ...inManage, path: '/sources', component: Sources });
const rules = createRoute({ ...inManage, path: '/rules', component: Rules, validateSearch: texts('draft') });
const manageTeams = createRoute({ ...inManage, path: '/teams', component: ManageTeams });
const flows = createRoute({ ...inManage, path: '/flows', component: Flows });
const missing = createRoute({ ...inManage, path: '/missing', component: Missing, validateSearch: texts('cursor') });
const people = createRoute({ ...inManage, path: '/people', component: People });
const bots = createRoute({ ...inManage, path: '/bots', component: Bots });
const history = createRoute({ ...inManage, path: '/history', component: History, validateSearch: texts('before') });
const account = createRoute({ ...inManage, path: '/account', component: Account });

const tree = root.addChildren([
  shell.addChildren([
    home,
    open,
    city,
    teams,
    team,
    groups,
    members,
    routes,
    noOwner,
    changes,
    weakSpots,
    calls,
    whatIf,
    setup,
    scan,
    setupTeams,
    manage.addChildren([manageHome, sources, missing, rules, manageTeams, flows, people, bots, history, account]),
  ]),
]);

export const router = createRouter({
  routeTree: tree,
  parseSearch: readAddress,
  stringifySearch: writeAddress,
  scrollRestoration: true,
  defaultErrorComponent: ({ error }) => <Failure error={error} retry={() => window.location.reload()} />,
});

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}
