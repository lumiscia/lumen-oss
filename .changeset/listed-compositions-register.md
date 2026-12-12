---
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-sdk": minor
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

Register compositions explicitly. `composition({ compositions: [intro, interview] })` and `new Composition({ compositions })` list the definitions a composition places, and `defineComposition({ compositions, assets })` lists the definitions a template places and the assets it reads. The root registers what it lists and what those list in turn, and declares its own assets with those of every registered definition; one asset name with two kinds, two different definitions with one name, and a definition that reaches itself are errors. A clip of a definition the enclosing composition or definition does not list throws where it is added; adding a clip no longer registers its template. A composition exposes `compositions` by name, and a definition its `name`, `props`, `template`, `assets` and `compositions`. A template nothing places is a `composition.unused` warning. Builder keys that describe the composition are the document's: `render_settings`, `blend_space` and `timeline: { fps, duration_frames }` (or `duration_seconds`) on the root and on `defineComposition`, which no longer takes `fps`, `duration` or `size`; `connect` takes `to_port`; and asset references expose `duration_frames` and `duration_seconds`.
