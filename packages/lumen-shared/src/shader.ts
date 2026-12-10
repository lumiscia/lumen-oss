import type { ShaderUniforms } from "@lumiscia/lumen-types";

import { shaderDefinition, type ShaderDefinition } from "./composition.js";
import { Expr } from "./expression.js";
import type { WgslShader, WgslShaderOptions, WgslUniforms } from "./types.js";

/** The longest `wgsl_shader` source, in UTF-8 bytes, the engine loads. */
const MAX_SHADER_SOURCE_BYTES = 256 * 1024;

function utf8Length(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

export function wgslShader<TUniforms extends WgslUniforms = Record<never, never>>(
  options: WgslShaderOptions<TUniforms>,
): WgslShader<TUniforms> {
  const { name } = options;
  if (name !== undefined && !/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
    throw new Error(
      `Shader name \`${name}\` must be letters, digits and \`_\`, not starting with a digit.`,
    );
  }
  const uniforms: WgslUniforms = options.uniforms ?? {};
  // Appended, since WGSL directives must lead the module and declarations may come in any order.
  const declarations = uniformDeclarations(uniforms);
  const source = declarations === "" ? options.shader : `${options.shader}\n\n${declarations}`;
  const bytes = utf8Length(source);
  if (bytes > MAX_SHADER_SOURCE_BYTES) {
    throw new Error(
      `Shader source is ${bytes} bytes; a shader is limited to ${MAX_SHADER_SOURCE_BYTES} bytes.`,
    );
  }
  const definition: ShaderDefinition | undefined =
    name === undefined ? undefined : { name, source };
  return {
    source,
    node: (values = {}, inputs) => {
      for (const [name, value] of Object.entries(values)) {
        const type = uniforms[name];
        if (type?.startsWith("vec3") && typeof value === "string" && value.length === 9) {
          throw new Error(`Uniform \`${name}\` is a vec3, so its colour cannot have alpha.`);
        }
        const length = Number(/^\s*array\s*<.*,\s*(\d+)\s*,?\s*>\s*$/.exec(type ?? "")?.[1]);
        if (Array.isArray(value) && value.length > length) {
          throw new Error(
            `Uniform \`${name}\` is a \`${type}\`, so it takes at most ${length} elements, got ${value.length}.`,
          );
        }
      }
      const node = {
        type: "wgsl_shader" as const,
        params: {
          shader: definition === undefined ? source : `shader:${definition.name}`,
          uniforms: Object.fromEntries(
            Object.entries(values).map(([name, value]) => [name, lowerExpr(value)]),
          ) as ShaderUniforms,
        },
        ...(inputs === undefined ? {} : { inputs }),
      };
      return definition === undefined
        ? node
        : Object.assign(node, { [shaderDefinition]: definition });
    },
  };
}

function uniformDeclarations(uniforms: WgslUniforms): string {
  const fields = Object.entries(uniforms);
  if (fields.length === 0) {
    return "";
  }

  const members = fields.map(([name, type]) => `    ${name}: ${type},\n`).join("");
  return `struct Uniforms {\n${members}}\n@group(0) @binding(1) var<uniform> uniforms: Uniforms;\n`;
}

function lowerExpr(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(lowerExpr);
  }
  return value instanceof Expr ? value.toString() : value;
}
