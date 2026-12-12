<script
    lang="ts"
    generics="Composition extends LumenPreviewComposition = LumenPreviewComposition"
>
    import { runtime } from "@lumiscia/lumen-preview/urls";
    import PreviewPlayer from "./PreviewPlayer.svelte";
    import type { LumenPreviewComposition } from "@lumiscia/lumen-preview";
    import type { PlayerOptions, PlayerProps } from "./types.js";

    // The full wasm, which renders 2D and 3D nodes.
    let props: PlayerProps<Composition> = $props();
</script>

<PreviewPlayer {...props as PlayerOptions} defaultRuntime={runtime} />
