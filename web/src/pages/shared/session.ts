import { useQuery } from '@tanstack/react-query';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';

export type Role = Schemas['Role'];
const RANK: Record<Role, number> = { viewer: 0, editor: 1, admin: 2 };

/** Whether the person may do what this role can do. The server checks it again, so this only hides buttons. */
export const useCan = (role: Role): boolean => {
  const user = useQuery(queries.session()).data?.user;
  return user ? RANK[user.role] >= RANK[role] : false;
};
