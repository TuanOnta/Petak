// Step 2: which team owns what.

import { useMutation, useQuery } from '@tanstack/react-query';
import { Link, useNavigate } from '@tanstack/react-router';
import { useEffect, useMemo, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { client, queries, refreshMap } from '../../api/queries';
import { Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { count, number } from '../../ui/words';
import { cityLabels, cityScene } from '../city/CityMap';
import { SceneStage } from '../shared/Stage';
import styles from './Setup.module.css';

export type RuleInput = Schemas['RuleInput'];
type RuleItem = Schemas['RuleItem'];

/** Only what the server wants back. */
export const asInput = (rule: RuleItem): RuleInput => ({
  id: rule.id ?? null,
  enabled: rule.enabled,
  field: rule.field,
  labelKey: rule.labelKey ?? null,
  patterns: rule.patterns,
  teamId: rule.teamId ?? null,
  teamName: rule.teamName,
});

export const useSaveRules = () =>
  useMutation({
    mutationFn: (items: readonly RuleInput[]) => answer(api.PUT('/api/team-rules', { body: { items: [...items] } })),
    onSuccess: async (saved) => {
      client.setQueryData(queries.rules().queryKey, saved);
      client.removeQueries({ queryKey: ['draft'] });
      await refreshMap();
    },
  });

/** What rules would find, without saving them. */
export const usePreview = (items: readonly RuleInput[] | undefined) =>
  useQuery({
    queryKey: ['preview', items],
    queryFn: ({ signal }) =>
      answer(api.POST('/api/team-rules/preview', { signal, body: { items: [...(items ?? [])] } })),
    enabled: items !== undefined,
    placeholderData: (old) => old,
  });

const FIELDS: Record<Schemas['RuleField'], string> = {
  namespace: 'Namespace',
  label: 'Label',
  name: 'Name',
  type: 'Type',
  source: 'Source',
};

export const TeamSetup = () => {
  useTitle('Who owns what');
  const navigate = useNavigate();
  const draft = useQuery(queries.draft());
  const [off, setOff] = useState<ReadonlySet<number>>(new Set());
  const items = useMemo(
    () => draft.data?.items.map((rule, i) => ({ ...asInput(rule), enabled: rule.enabled && !off.has(i) })),
    [draft.data, off],
  );
  const preview = usePreview(off.size > 0 ? items : undefined);
  const save = useSaveRules();
  const shown = off.size > 0 ? (preview.data ?? draft.data) : draft.data;
  const scene = useMemo(() => shown && cityScene(shown), [shown]);
  const labels = useMemo(() => shown && cityLabels(shown), [shown]);
  // A new source can bring new namespaces, so an old draft is not good enough.
  useEffect(() => () => client.removeQueries({ queryKey: ['draft'] }), []);
  if (draft.isPending) return <Loading what="Looking at namespaces and labels" />;
  if (draft.isError) return <Failure error={draft.error} retry={() => void draft.refetch()} />;
  const flip = (place: number) =>
    setOff((old) => {
      const next = new Set(old);
      if (!next.delete(place)) next.add(place);
      return next;
    });
  const rules = draft.data.items;
  return (
    <>
      <section className={styles.teams}>
        <p className={styles.stepNumber}>Step 2 of 2</p>
        <h1 className={styles.question}>
          <em>{count(draft.data.owned + draft.data.unowned, 'asset')}.</em> Who owns them?
        </h1>
        <p className={ui.lead}>
          {rules.length > 0
            ? 'We drafted a rule for each team from your namespaces and labels. Turn off any that look wrong. New assets that match join the same team.'
            : 'There are no namespaces or labels to draft rules from. You can write rules yourself, or choose an owner for every asset.'}
        </p>
        {rules.length > 0 && (
          <table className={styles.rules}>
            <caption className="unseen">Drafted rules</caption>
            <thead>
              <tr>
                <th scope="col" style={{ width: '13%' }}>
                  Use
                </th>
                <th scope="col" style={{ width: '47%' }}>
                  If an asset has
                </th>
                <th scope="col" style={{ width: '26%' }}>
                  It belongs to
                </th>
                <th scope="col" style={{ width: '14%' }}>
                  Found
                </th>
              </tr>
            </thead>
            <tbody>
              {rules.map((rule, i) => {
                const on = rule.enabled && !off.has(i);
                return (
                  // biome-ignore lint/suspicious/noArrayIndexKey: the order of the draft never changes here
                  <tr key={i} data-on={on}>
                    <td>
                      <label className={styles.use}>
                        <input
                          type="checkbox"
                          checked={on}
                          disabled={!rule.enabled}
                          aria-label={`Use the rule for ${rule.teamName}`}
                          onChange={() => flip(i)}
                        />
                      </label>
                    </td>
                    <td>
                      {FIELDS[rule.field]}{' '}
                      <code className={styles.pattern}>
                        {rule.labelKey ? `${rule.labelKey}=` : ''}
                        {rule.patterns.slice(0, 4).join(', ')}
                        {rule.patterns.length > 4 && `, and ${rule.patterns.length - 4} more`}
                      </code>
                    </td>
                    <td style={{ fontWeight: 800 }}>{rule.teamName}</td>
                    <td>{number(shown?.items[i]?.assets ?? rule.assets)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
        {shown && (
          <p aria-live="polite" className={styles.sum}>
            {number(shown.owned)} have a team. <span>{number(shown.unowned)} have no owner yet.</span>
          </p>
        )}
        <Mistake error={save.error ?? preview.error} />
        <div className={styles.buttons}>
          <Link to="/setup" className={ui.quiet}>
            Back
          </Link>
          <Link to="/manage/rules" search={{ draft: 'yes' }} className={ui.quiet}>
            Edit the rules
          </Link>
          <button
            type="button"
            className={ui.main}
            disabled={save.isPending}
            onClick={() => items && save.mutate(items, { onSuccess: () => void navigate({ to: '/city' }) })}
          >
            {save.isPending ? 'Saving' : 'Open the city'}
          </button>
        </div>
      </section>
      <main className={styles.preview}>
        {scene && labels && <SceneStage scene={scene} labels={labels} title="The city with these rules" />}
      </main>
    </>
  );
};
