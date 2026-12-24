# Asset icons

One SVG file per icon. Put this folder in the repo at `web/src/icons/`.

| Path                            | What it holds                                                     |
| ------------------------------- | ----------------------------------------------------------------- |
| `assets/<group>/<id>.svg`       | 353 asset types, such as `assets/kubernetes/deployment.svg`       |
| `technologies/<group>/<id>.svg` | 145 technology badges, such as `technologies/data/postgresql.svg` |
| `assets.json`                   | The list of asset types                                           |
| `technologies.json`             | The list of technologies                                          |

## Fields

`assets.json`

- `id`: stable name, used in the database and as the file name
- `name`: label for people
- `group`: folder and filter
- `file`: path to the SVG
- `building`: which of the city's eight building shapes to draw: `net`, `gate`, `svc`, `work`, `db`, `cache`, `queue` or `vm`
- `kubernetesKind`: the Kubernetes kind this icon stands for, when there is one

`technologies.json`

- `id`, `name`, `group`, `file`: as above
- `simpleIcon`: name of the official logo in the `simple-icons` npm package (checked against version 16.41.0). Missing when that package has no logo for it.

## How the app picks an icon

1. The asset type picks the main icon and the building.
2. The technology, if known, adds its badge to the label.
3. If the type is not in `assets.json`, use `unknown` and show the raw type name. Never hide the asset.

The badges are letters inside a shape, not company logos. To show real logos, use `simpleIcon` and check each brand's own rules first.

## Drawing rules

- 24 x 24 grid, one path, no fill, round caps and joins
- Line width 1.75 for assets and 1.6 for technology badges
- Colour is `currentColor`, so CSS sets it
- A variant keeps its base shape and puts one small mark in the lower right corner
- The icon must still be readable at 18 px

## Adding an icon

1. Add the SVG file to the right group folder.
2. Add its entry to the matching JSON file.
3. Run the tests. They must fail when an entry has no file, a file has no entry, an `id` appears twice, or the collector can produce a type that is not in the list.
