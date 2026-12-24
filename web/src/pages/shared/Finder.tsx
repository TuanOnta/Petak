// The search that is on most pages. It finds assets, types, and teams.

import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { type ReactNode, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { type Option, Picker } from '../../ui/Picker';
import { ui, useSettled } from '../../ui/parts';
import { brief, count, fullName, kind } from '../../ui/words';
import { OnlyHere } from './Clusters';
import styles from './Finder.module.css';
import jump from './Jump.module.css';

type Item = Schemas['SearchItem'];

const TEAM = 'M12 3l9 5l-9 5l-9-5zM3 8v6l9 5l9-5V8';

/** `where` also says the namespace when the name alone is enough. */
const optionOf = (item: Item, where: boolean): Option => {
  switch (item.kind) {
    case 'team':
      return {
        id: `team ${item.team.id}`,
        name: item.team.name,
        sub: `Team, ${count(item.assets, 'asset')}`,
        icon: TEAM,
      };
    case 'group':
      return {
        id: item.group.id,
        name: item.group.name,
        sub: [
          kind({ ...item.group, within: item.group.within ?? (where ? item.group.namespace : null) }),
          item.group.team?.name ?? 'No owner',
          ...(item.group.missingSince ? ['not seen any more'] : []),
        ].join(', '),
        icon: typeIcon(item.group.type).path,
      };
    case 'member': {
      const { unit, assets, type } = item.group;
      const name = fullName(item.group);
      return {
        id: item.id,
        name: item.name,
        sub: assets > 1 ? `One of ${count(assets, unit.one, unit.many)} in ${name}` : `Part of ${name}`,
        icon: typeIcon(type).path,
      };
    }
  }
};

/** What the results are, when they are not simply what someone typed. */
export const lead = (fit: Schemas['Fit'] | undefined, typed: string): string | undefined => {
  if (fit === 'named') return 'This is about';
  return fit === 'similar' ? `${nothing(typed)}. Did you mean` : undefined;
};

export const nothing = (typed: string): string => `Nothing matches “${brief(typed, 60)}”`;

/** The results for a text, and what happens when one is chosen. */
export const useFinder = (text: string) => {
  const navigate = useNavigate();
  const settled = useSettled(text.trim(), 120);
  const found = useQuery(queries.search(settled));
  const items = settled ? (found.data?.items ?? []) : [];
  const fit = found.data?.fit ?? 'words';
  const options = items.map((item) => optionOf(item, fit === 'named'));
  const pick = (option: Option) => {
    const item = items[options.findIndex((one) => one.id === option.id)];
    if (item?.kind === 'team') void navigate({ to: '/city', search: { team: item.team.id } });
    if (item?.kind === 'group')
      void navigate({
        to: '/teams/$team',
        params: { team: item.view.teamId ?? NOBODY },
        search: { asset: item.group.id },
      });
    if (item?.kind === 'member') {
      void navigate({
        to: '/assets/$asset/members',
        params: { asset: item.group.id },
        search: { q: item.name, team: item.view.teamId ?? NOBODY },
      });
    }
  };
  // While the answer is on its way, nothing is said about it yet.
  const ready = settled === text.trim() && !found.isPlaceholderData && (found.isSuccess || found.isError);
  const lost = found.isError || (ready && options.length === 0);
  const heading = found.isError
    ? 'The search did not work. Try again.'
    : lost
      ? nothing(text.trim())
      : options.length > 0
        ? lead(fit, text.trim())
        : undefined;
  return { options, pick, heading, lost, exact: fit === 'words', ready };
};

/** The column on the left of a map: the search, and below it whatever the page shows. */
export const Panel = ({
  children,
  wide = true,
  search = true,
}: {
  children: ReactNode;
  wide?: boolean;
  search?: boolean;
}) => {
  const [text, setText] = useState('');
  const { options, pick, heading, lost, ready } = useFinder(text);
  const searching = text.trim() !== '';
  return (
    <section className={styles.panel} data-wide={wide} aria-label="Details">
      {search && (
        <Picker
          label="Find an asset or team"
          placeholder="Find an asset or team"
          text={text}
          onText={setText}
          options={options}
          open={searching}
          ready={ready}
          onPick={(option) => {
            setText('');
            pick(option);
          }}
          heading={
            <h2 className={styles.heading} aria-live="polite">
              {heading ?? 'Jump to'}
            </h2>
          }
          note={lost && <p className={ui.lead}>Check the spelling, or try a type or a team, such as “database”.</p>}
        >
          {!searching && (
            <span className={jump.hint} aria-hidden="true">
              Ctrl K
            </span>
          )}
          {searching && (
            <button type="button" className={styles.clear} aria-label="Clear the search" onClick={() => setText('')}>
              <Icon name="close" size={18} />
            </button>
          )}
        </Picker>
      )}
      {!(search && searching) && <OnlyHere />}
      {!(search && searching) && children}
    </section>
  );
};
