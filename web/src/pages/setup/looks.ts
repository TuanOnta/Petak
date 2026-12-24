// What a team rule can look at, for people.

import type { Schemas } from '../../api/client';

/** What a rule can look at. A label of the namespace is a label that everything in the namespace gets from it. */
export type Look = Schemas['RuleField'] | 'place';
const PLACE = 'namespace/';

export const LOOKS: Record<Look, string> = {
  namespace: 'Namespace',
  place: 'Namespace label',
  label: 'Label',
  name: 'Name',
  type: 'Type',
  source: 'Source',
};

interface Looking {
  readonly field: Schemas['RuleField'];
  readonly labelKey?: string | null | undefined;
}

export const lookOf = ({ field, labelKey }: Looking): { look: Look; label: string } =>
  labelKey?.startsWith(PLACE)
    ? { look: 'place', label: labelKey.slice(PLACE.length) }
    : { look: field, label: labelKey ?? '' };

export const looking = (look: Look, label: string): { field: Schemas['RuleField']; labelKey: string | null } => {
  if (look === 'place') return { field: 'label', labelKey: PLACE + label };
  return { field: look, labelKey: look === 'label' ? label : null };
};
