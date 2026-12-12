export { composition, type RootOptions } from "./root.js";
export { Composition } from "./composition.js";
export * from "./expression.js";
export { expressions } from "./expressions.js";
export { nodes } from "./nodes.js";
export { audioClip, type AudioPlacement, type TimedAudioClip } from "./audio-clip.js";
export { defineAssets, isAssetRef, type DefinedAssets } from "./assets.js";
export { wgslShader } from "./shader.js";
export { defineComposition, defineProps, prop, type DefinedProps } from "./template.js";
export type * from "@lumiscia/lumen-types";
export type {
  AnyCompositionDefinition,
  AssetPropDeclaration,
  AssetPropKind,
  AssetRead,
  AudioClipOptions,
  AudioTrackOptions,
  ClipOptions,
  ClipPropInputs,
  ClipReference,
  ClipValue,
  CompositionDefinition,
  CompositionDefinitionOptions,
  CompositionOptions,
  ConnectOptions,
  DefinitionAssets,
  ConnectSource,
  ExpressionInput,
  NodeFunctions,
  NodeInput,
  NodeMatteOf,
  NodeMattes,
  NodeOutput,
  NodeOutputOf,
  NodeOuts,
  NodeProps,
  NodeReference,
  NodeSource,
  NodeValue,
  PropDeclaration,
  PropDeclarations,
  PropReads,
  PropType,
  RenderSettingsInput,
  RootDefinitionOptions,
  Size,
  TemplateOutput,
  TemplateTimelineInput,
  TimelineInput,
  TimeRemapReference,
  TimeRemapValue,
  TypedNode,
  WgslArrayElement,
  WgslShader,
  WgslShaderOptions,
  WgslUniformType,
  WgslUniformValue,
  WgslUniformValues,
  WgslUniforms,
} from "./types.js";
