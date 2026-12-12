<script lang="ts">
    import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";

    import Player from "../src/lib/Player.svelte";
    import type { LumenPreviewContext } from "../src/lib/preview.svelte.js";

    type LumenComposition = Extract<LumenPreviewComposition, { readonly nodes: unknown }>;
    type Ref<Name extends string> = { readonly type: "asset"; readonly name: Name; readonly kind: "image" };
    type Film = {
        toJSON(): LumenComposition;
        readonly assets: { readonly logo: Ref<"logo"> };
    };

    let { film, preview }: { film: Film; preview: LumenPreviewContext } = $props();
</script>

<!-- Type checks only; player.types.ts checks the bindings it refuses. -->
<Player {preview} composition={film} assets={{ logo: "logo.png" }} />
