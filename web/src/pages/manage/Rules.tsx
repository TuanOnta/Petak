// The rules that find a team for every asset. Their order matters: the first one that matches wins.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, useNavigate } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { Icon } from '../../ui/Icon';
import { Empty, Failure, Loading, Mistake, ui, useSettled, useTitle } from '../../ui/parts';
import { number } from '../../ui/words';
import { asInput, type RuleInput, usePreview, useSaveRules } from '../setup/TeamSetup';
import { useCan } from '../shared/session';
import { Head } from './Manage';
import styles from './Manage.module.css';

const route = getRouteApi('/shell/manage/rules');

type Field = Schemas['RuleField'];

const FIELDS: readonly (readonly [Field, string, string])[] = [
  ['namespace', 'Namespace', 'payment-*'],
  ['label', 'Label', 'payment'],
  ['name', 'Name', 'legacy-*'],
  ['type', 'Type', 'kubernetes-node'],
  ['source', 'Source', 'Production cluster'],
];

interface Row {
  /** Stays the same while the order changes. */
  readonly key: number;
  readonly rule: RuleInput;
  /** What is typed, before it is split. */
  readonly text: string;
}

let keys = 0;
const rowOf = (rule: RuleInput): Row => ({ key: keys++, rule, text: rule.patterns.join(', ') });
const split = (text: string): string[] =>
  text
    .split(',')
    .map((one) => one.trim())
    .filter(Boolean);
const complete = ({ rule }: Row): boolean =>
  rule.patterns.length > 0 && rule.teamName.trim() !== '' && (rule.field !== 'label' || Boolean(rule.labelKey?.trim()));

export const Rules = () => {
  useTitle('Team rules');
  const { draft: wanted } = route.useSearch();
  const navigate = useNavigate();
  const admin = useCan('admin');
  const saved = useQuery(queries.rules());
  const draft = useQuery({ ...queries.draft(), enabled: wanted === 'yes' && admin });
  const teams = useQuery(queries.teams()).data?.items ?? [];
  const [rows, setRows] = useState<readonly Row[]>();
  const [changed, setChanged] = useState(false);
  const save = useSaveRules();

  const start = wanted === 'yes' && admin ? draft.data : saved.data;
  useEffect(() => {
    if (!start || changed) return;
    setRows(start.items.map((rule) => rowOf(asInput(rule))));
  }, [start, changed]);

  const ready = rows?.every(complete) ?? false;
  const dirty = changed || (wanted === 'yes' && (start?.items.some((rule) => !rule.id) ?? false));
  const settled = useSettled(rows, 350);
  const preview = usePreview(
    admin && dirty && ready && settled ? settled.filter(complete).map((row) => row.rule) : undefined,
  );

  if (saved.isPending || (wanted === 'yes' && admin && draft.isPending) || !rows)
    return saved.isError ? <Failure error={saved.error} /> : <Loading />;
  if (saved.isError) return <Failure error={saved.error} retry={() => void saved.refetch()} />;
  if (draft.isError) return <Failure error={draft.error} retry={() => void draft.refetch()} />;

  const edit = (next: readonly Row[]) => {
    setRows(next);
    setChanged(true);
    save.reset();
  };
  const change = (key: number, rule: Partial<RuleInput>, text?: string) =>
    edit(
      rows.map((row) => (row.key === key ? { ...row, rule: { ...row.rule, ...rule }, text: text ?? row.text } : row)),
    );
  const move = (place: number, by: number) => {
    const next = [...rows];
    const [row] = next.splice(place, 1);
    if (row) next.splice(place + by, 0, row);
    edit(next);
  };
  const add = () =>
    edit([
      ...rows,
      rowOf({ id: null, enabled: true, field: 'namespace', labelKey: null, patterns: [], teamId: null, teamName: '' }),
    ]);
  const reset = () => {
    setChanged(false);
    save.reset();
    setRows(saved.data.items.map((rule) => rowOf(asInput(rule))));
    if (wanted) void navigate({ to: '/manage/rules', search: {} });
  };
  const found = dirty && preview.data && preview.data.items.length === rows.length ? preview.data : start;
  const sums = dirty ? (preview.data ?? start) : start;
  const wrong = save.error ?? (dirty ? preview.error : undefined);

  return (
    <>
      <Head
        title="Team rules"
        about="The first rule that matches decides. A source that names a team, and a person who chose one, always win over rules."
      >
        {admin && wanted !== 'yes' && (
          <button
            type="button"
            className={ui.lite}
            onClick={() => void navigate({ to: '/manage/rules', search: { draft: 'yes' } })}
          >
            Draft rules for the rest
          </button>
        )}
        {admin && (
          <button type="button" className={ui.solid} onClick={add}>
            Add a rule
          </button>
        )}
      </Head>
      {rows.length === 0 ? (
        <Empty title="No rules yet">
          <p>Without rules, an asset only has an owner when its source names one or when a person chooses one.</p>
        </Empty>
      ) : (
        <table className={`${ui.table} ${styles.dense}`}>
          <caption className="unseen">Team rules, in order</caption>
          <thead>
            <tr>
              {admin && <th scope="col">Order</th>}
              <th scope="col">Use</th>
              <th scope="col">If an asset has</th>
              <th scope="col" style={{ width: '32%' }}>
                That is
              </th>
              <th scope="col">It belongs to</th>
              <th scope="col">Found</th>
              {admin && (
                <th scope="col">
                  <span className="unseen">Remove</span>
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {rows.map(({ key, rule, text }, place) => (
              <tr key={key} style={rule.enabled ? undefined : { opacity: 0.6 }}>
                {admin && (
                  <td>
                    <span className={styles.order}>
                      <button
                        type="button"
                        aria-label={`Move rule ${place + 1} up`}
                        disabled={place === 0}
                        onClick={() => move(place, -1)}
                      >
                        <Icon name="up" />
                      </button>
                      <button
                        type="button"
                        aria-label={`Move rule ${place + 1} down`}
                        disabled={place === rows.length - 1}
                        onClick={() => move(place, 1)}
                      >
                        <Icon name="down" />
                      </button>
                    </span>
                  </td>
                )}
                <td>
                  <label className={ui.check}>
                    <input
                      type="checkbox"
                      checked={rule.enabled}
                      disabled={!admin}
                      aria-label={`Use rule ${place + 1}`}
                      onChange={(event) => change(key, { enabled: event.target.checked })}
                    />
                  </label>
                </td>
                <td>
                  {admin ? (
                    <>
                      <select
                        className={styles.input}
                        aria-label={`What rule ${place + 1} looks at`}
                        value={rule.field}
                        onChange={(event) => {
                          const field = FIELDS.find(([id]) => id === event.target.value)?.[0] ?? 'namespace';
                          change(key, { field, labelKey: field === 'label' ? (rule.labelKey ?? '') : null });
                        }}
                      >
                        {FIELDS.map(([id, name]) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </select>
                      {rule.field === 'label' && (
                        <input
                          className={`${styles.input} ${styles.mono}`}
                          style={{ marginTop: 6 }}
                          aria-label={`The label of rule ${place + 1}`}
                          placeholder="team"
                          value={rule.labelKey ?? ''}
                          onChange={(event) => change(key, { labelKey: event.target.value })}
                        />
                      )}
                    </>
                  ) : (
                    `${FIELDS.find(([id]) => id === rule.field)?.[1]}${rule.labelKey ? ` ${rule.labelKey}` : ''}`
                  )}
                </td>
                <td>
                  {admin ? (
                    <input
                      className={`${styles.input} ${styles.mono}`}
                      aria-label={`Values of rule ${place + 1}, separated by commas. A star matches anything`}
                      placeholder={FIELDS.find(([id]) => id === rule.field)?.[2]}
                      value={text}
                      onChange={(event) => change(key, { patterns: split(event.target.value) }, event.target.value)}
                    />
                  ) : (
                    <code className={styles.mono}>{text}</code>
                  )}
                </td>
                <td>
                  {admin ? (
                    <input
                      className={styles.input}
                      aria-label={`Team of rule ${place + 1}`}
                      list="teams"
                      maxLength={80}
                      placeholder="A team, or a new one"
                      value={rule.teamName}
                      onChange={(event) => {
                        const team = teams.find(
                          (one) => one.name.toLowerCase() === event.target.value.trim().toLowerCase(),
                        );
                        change(key, { teamName: event.target.value, teamId: team?.id ?? null });
                      }}
                    />
                  ) : (
                    rule.teamName
                  )}
                </td>
                <td>{found?.items[place] ? number(found.items[place].assets) : ''}</td>
                {admin && (
                  <td>
                    <button
                      type="button"
                      className={styles.small}
                      aria-label={`Remove rule ${place + 1}`}
                      onClick={() => edit(rows.filter((row) => row.key !== key))}
                    >
                      <Icon name="close" size={18} />
                    </button>
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <datalist id="teams">
        {teams.map((team) => (
          <option key={team.id} value={team.name} />
        ))}
      </datalist>
      <Mistake error={wrong} />
      <div className={styles.bar}>
        <p aria-live="polite" className={ui.grow} style={{ fontWeight: 700 }}>
          {sums && `${number(sums.owned)} assets have a team. ${number(sums.unowned)} have no owner.`}
          {dirty && !ready && ' Fill in every rule to see what they find.'}
        </p>
        {dirty && (
          <>
            <button type="button" className={ui.lite} onClick={reset}>
              Discard
            </button>
            <button
              type="button"
              className={ui.solid}
              disabled={!ready || save.isPending}
              onClick={() =>
                save.mutate(
                  rows.map((row) => row.rule),
                  {
                    onSuccess: () => {
                      setChanged(false);
                      if (wanted) void navigate({ to: '/manage/rules', search: {} });
                    },
                  },
                )
              }
            >
              {save.isPending ? 'Saving' : 'Save the rules'}
            </button>
          </>
        )}
        {save.isSuccess && !dirty && <span role="status">Saved</span>}
      </div>
    </>
  );
};
