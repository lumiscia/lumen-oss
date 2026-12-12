# Migration tool

Moves code and compositions to the current authoring and media APIs. It reads what
`@lumiscia/lumen-sdk` and `@lumiscia/lumen-shared` export, and which composition fields name media,
from this checkout, so run it from the checkout that matches the version you're moving to.

```sh
pnpm install
pnpm --filter @lumiscia/migrate migrate path/to/app                         # report only
pnpm --filter @lumiscia/migrate migrate --write path/to/app                 # apply
pnpm --filter @lumiscia/migrate migrate --write --expressions path/to/app   # also expressions
```

Paths are relative to where you run pnpm. Directories are searched for `.ts`, `.tsx`, `.mts`,
`.cts`, `.js`, `.jsx`, `.mjs`, `.cjs` and `.json` files, skipping `node_modules`, `dist` and `.git`.
A second run changes nothing, so it is safe to run again after editing by hand.

## What it changes

- **Imports.** Names `@lumiscia/lumen-sdk` no longer exports, such as `composition`, `nodes` and
  `defineAssets`, move to an import (or `export … from`) of `@lumiscia/lumen-shared`; client names
  such as `Lumen` stay. A package that now imports `@lumiscia/lumen-shared` without declaring it is
  reported: add it at the same version as `@lumiscia/lumen-sdk`.
- **Expressions**, with `--expressions`. Expression builders imported by name become members of
  `expressions as e` under their engine names: `textWidth(title)` becomes `e.text_width(title)`,
  `sin(time)` becomes `e.sin(e.time)`. `ease` and `prop` stay named imports.
- **Media references in JSON.** In a composition's media fields (sources, environment maps, LUTs,
  audio clip `source_id`, a clip's asset props) and font families, `asset:<id>` and `lumen:<id>`
  become plain names bound to the same media:

  ```json
  { "type": "media_in", "params": { "source": "m_123" } }
  ```

  A composition `intro.json` gets its bindings in `intro.assets.json`, one name a line, as
  `"m_123": { "media": "m_123" }`. A name already bound there to the same media is reused, so to
  keep a name of your own, add it to that file before migrating. A render or check request body (a
  file with a `composition`) gets the bindings in its `assets`. Send them as the request's `assets`,
  or with the SDK:

  ```ts
  await lumen.render(composition, { assets: { m_123: { media: "m_123" } } });
  ```

## What it reports

Each finding is `file:line:column kind: message`, at its position in the migrated file.

- `manual`: code it can't rewrite. `assetSource(upload)` and `asset:` or `lumen:` strings in code
  put a media ID into the composition; use a plain name and pass `assets: { <name>: upload }` to
  `render` or `check` instead. Namespace, default and dynamic imports of `@lumiscia/lumen-sdk`,
  `export *` from it, and expression builders a module re-exports are reported too.
- `dynamic`: an expression that names media with `asset:` or `lumen:`. Bind a plain name and read it
  instead.
- `ambiguous`: left unchanged. An `asset:` string outside a media or font field, an ID that already
  names other media in the composition or the request's `media`, media bound under several names,
  or `e` already declared where an expression builder is used.
