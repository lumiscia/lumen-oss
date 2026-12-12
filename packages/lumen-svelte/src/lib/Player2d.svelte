<script
    lang="ts"
    generics="Composition extends LumenPreviewComposition = LumenPreviewComposition"
>
    import { runtime2d } from "@lumiscia/lumen-preview/urls-2d";
    import PreviewPlayer from "./PreviewPlayer.svelte";
    import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";
    import type { PlayerOptions, PlayerProps } from "./types.js";

    // The smaller 2D-only wasm, which reports 3D nodes as `node.unsupported`.
    let props: PlayerProps<Composition> = $props();
</script>

<PreviewPlayer {...props as PlayerOptions} defaultRuntime={runtime2d} />
