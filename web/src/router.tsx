// Which address shows which page.

import { useQuery } from '@tanstack/react-query';
import { createRootRoute, createRoute, createRouter, Link, Outlet, redirect } from '@tanstack/react-router';
import { queries } from './api/queries';
import { City } from './pages/city/City';
import { Home } from './pages/home/Home';
import { Flows } from './pages/manage/Flows';
import { Manage } from './pages/manage/Manage';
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
import { Shell } from './pages/shared/Shell';
import { SignIn } from './pages/signin/SignIn';
import { Team } from './pages/team/Team';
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
const people = createRoute({ ...inManage, path: '/people', component: People });
const history = createRoute({ ...inManage, path: '/history', component: History, validateSearch: texts('before') });
const account = createRoute({ ...inManage, path: '/account', component: Account });

const tree = root.addChildren([
  shell.addChildren([
    home,
    city,
    teams,
    team,
    groups,
    members,
    routes,
    noOwner,
    setup,
    scan,
    setupTeams,
    manage.addChildren([manageHome, sources, rules, manageTeams, flows, people, history, account]),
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
