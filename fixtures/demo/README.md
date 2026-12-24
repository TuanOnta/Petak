# Demo company

`world.json` is a small, invented company: 8 teams, 51 groups, 1,347 members, and 52 `calls` edges. A group with `"team": null` has no owner. `flows` names the journeys that use an edge.

`expected.json` holds the correct answers:

- `impact`: for every group, the affected groups in alphabetical order, their total members, and the team view that opens from search (`null` is "No owner")
- `routes`: total number of routes, the shortest ones (up to 3), and whether only the opposite direction works

If an impact or route rule changes, change these answers in the same commit and say why.

A group with `"members": 1` is one real asset, so `petak seed` creates no member rows for it.
