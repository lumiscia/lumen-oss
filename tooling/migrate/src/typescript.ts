import path from "node:path";

import ts from "typescript";

import { applyEdits, mapOffset, position, type Edit, type Finding } from "./edits.js";
import { sdkModule, sharedModule, type Surface } from "./surface.js";

export interface SourceOptions {
  /** Also turn named expression builders into members of `expressions as e`. */
  readonly expressions?: boolean;
}

export interface SourceResult {
  readonly text: string;
  readonly findings: readonly Finding[];
  /** Whether the result imports `@lumiscia/lumen-shared`. */
  readonly importsShared: boolean;
}

interface Pass {
  readonly edits: readonly Edit[];
  /** Offsets into the pass's input. */
  readonly findings: readonly (Omit<Finding, "line" | "column"> & { offset: number })[];
}

type PassFinding = Pass["findings"][number];

const namespaceName = "e";
const referencePrefix = /^(asset|lumen):/;

/** Migrates one JavaScript or TypeScript module. Findings point into the returned text. */
export function migrateSource(
  fileName: string,
  text: string,
  surface: Surface,
  options: SourceOptions = {},
): SourceResult {
  const passes = [(input: string) => moveAuthoringImports(fileName, input, surface)];
  if (options.expressions) {
    passes.push((input) => useExpressionNamespace(fileName, input, surface));
  }
  passes.push((input) => reportReferences(fileName, input));

  let output = text;
  let offsets: number[] = [];
  const pending: PassFinding[] = [];
  for (const run of passes) {
    const pass = run(output);
    for (const finding of pass.findings) {
      pending.push(finding);
      offsets.push(finding.offset);
    }
    offsets = offsets.map((offset) => mapOffset(pass.edits, offset));
    output = applyEdits(output, pass.edits);
  }

  const findings = pending.map((finding, index) => ({
    ...position(output, offsets[index]!),
    kind: finding.kind,
    message: finding.message,
  }));
  const { sourceFile } = parse(fileName, output);
  const importsShared = sourceFile.statements.some(
    (statement) =>
      (ts.isImportDeclaration(statement) || ts.isExportDeclaration(statement)) &&
      moduleName(statement) === sharedModule,
  );
  return { text: output, findings, importsShared };
}

/** Splits imports and re-exports of `@lumiscia/lumen-sdk` so authoring names come from `@lumiscia/lumen-shared`. */
function moveAuthoringImports(fileName: string, text: string, surface: Surface): Pass {
  const { sourceFile } = parse(fileName, text);
  const edits: Edit[] = [];
  const findings: PassFinding[] = [];
  const manual = (node: ts.Node, message: string) =>
    findings.push({ offset: node.getStart(sourceFile), kind: "manual", message });

  for (const statement of sourceFile.statements) {
    if (
      ts.isImportEqualsDeclaration(statement) &&
      ts.isExternalModuleReference(statement.moduleReference) &&
      ts.isStringLiteral(statement.moduleReference.expression) &&
      statement.moduleReference.expression.text === sdkModule
    ) {
      manual(
        statement,
        `Import authoring names from ${sharedModule}; \`import = require\` isn't rewritten.`,
      );
      continue;
    }
    if (!ts.isImportDeclaration(statement) && !ts.isExportDeclaration(statement)) continue;
    if (moduleName(statement) !== sdkModule) continue;

    let elements: readonly (ts.ImportSpecifier | ts.ExportSpecifier)[];
    let list: ts.NamedImports | ts.NamedExports;
    let typeOnly: boolean;
    if (ts.isImportDeclaration(statement)) {
      const clause = statement.importClause;
      if (!clause) continue;
      if (clause.name || !clause.namedBindings || !ts.isNamedImports(clause.namedBindings)) {
        manual(
          statement,
          `Default and namespace imports of ${sdkModule} aren't rewritten; import authoring names from ${sharedModule}.`,
        );
        continue;
      }
      list = clause.namedBindings;
      elements = list.elements;
      typeOnly = clause.isTypeOnly;
    } else {
      if (!statement.exportClause || !ts.isNamedExports(statement.exportClause)) {
        manual(
          statement,
          `\`export *\` from ${sdkModule} no longer includes authoring names; re-export them from ${sharedModule}.`,
        );
        continue;
      }
      list = statement.exportClause;
      elements = list.elements;
      typeOnly = statement.isTypeOnly;
    }

    const keep: string[] = [];
    const move: string[] = [];
    for (const element of elements) {
      const name = (element.propertyName ?? element.name).text;
      if (surface.sdk.has(name)) {
        keep.push(element.getText(sourceFile));
      } else if (surface.shared.has(name)) {
        move.push(element.getText(sourceFile));
      } else {
        keep.push(element.getText(sourceFile));
        manual(element, `\`${name}\` isn't exported by ${sdkModule} or ${sharedModule}.`);
      }
    }
    if (move.length === 0) continue;

    const specifier = statement.moduleSpecifier!;
    if (keep.length === 0) {
      edits.push({
        start: specifier.getStart(sourceFile) + 1,
        end: specifier.end - 1,
        text: sharedModule,
      });
      continue;
    }
    const quote = specifier.getText(sourceFile)[0];
    const keyword = ts.isImportDeclaration(statement) ? "import" : "export";
    const semicolon = statement.getText(sourceFile).endsWith(";") ? ";" : "";
    edits.push(replaceList(text, sourceFile, statement, list, keep));
    const head = `${keyword} ${typeOnly ? "type " : ""}`;
    const tail = ` from ${quote}${sharedModule}${quote}${semicolon}`;
    edits.push({
      start: statement.end,
      end: statement.end,
      text: `\n${head}${namedList(head, move, tail)}${tail}`,
    });
  }

  const visit = (node: ts.Node) => {
    if (
      (ts.isCallExpression(node) &&
        (node.expression.kind === ts.SyntaxKind.ImportKeyword ||
          (ts.isIdentifier(node.expression) && node.expression.text === "require")) &&
        node.arguments[0] !== undefined &&
        ts.isStringLiteralLike(node.arguments[0]) &&
        node.arguments[0].text === sdkModule) ||
      (ts.isImportTypeNode(node) &&
        ts.isLiteralTypeNode(node.argument) &&
        ts.isStringLiteral(node.argument.literal) &&
        node.argument.literal.text === sdkModule)
    ) {
      manual(
        node,
        `Dynamic imports of ${sdkModule} aren't rewritten; authoring names come from ${sharedModule}.`,
      );
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return { edits, findings };
}

/** Replaces named expression builders from `@lumiscia/lumen-shared` with members of `expressions as e`. */
function useExpressionNamespace(fileName: string, text: string, surface: Surface): Pass {
  const { sourceFile, checker } = parse(fileName, text);
  const edits: Edit[] = [];
  const findings: PassFinding[] = [];

  const declarations = sourceFile.statements.filter(
    (
      statement,
    ): statement is ts.ImportDeclaration & { importClause: { namedBindings: ts.NamedImports } } =>
      ts.isImportDeclaration(statement) &&
      moduleName(statement) === sharedModule &&
      statement.importClause !== undefined &&
      !statement.importClause.isTypeOnly &&
      statement.importClause.namedBindings !== undefined &&
      ts.isNamedImports(statement.importClause.namedBindings),
  );
  const specifiers = declarations.flatMap((declaration) => [
    ...declaration.importClause.namedBindings.elements,
  ]);
  const importedName = (specifier: ts.ImportSpecifier) =>
    (specifier.propertyName ?? specifier.name).text;
  const existing = specifiers.find(
    (specifier) => !specifier.isTypeOnly && importedName(specifier) === "expressions",
  );
  const namespace = existing?.name.text ?? namespaceName;
  const namespaceSymbol = existing && checker.getSymbolAtLocation(existing.name);

  const candidates = new Map<ts.Symbol, { specifier: ts.ImportSpecifier; member: string }>();
  for (const specifier of specifiers) {
    const member = surface.expressions.get(importedName(specifier));
    const symbol = checker.getSymbolAtLocation(specifier.name);
    if (!specifier.isTypeOnly && member !== undefined && symbol) {
      candidates.set(symbol, { specifier, member });
    }
  }
  if (candidates.size === 0) return { edits, findings };

  const shadowed = (location: ts.Node) =>
    checker
      .getSymbolsInScope(location, ts.SymbolFlags.All)
      .some((symbol) => symbol.name === namespace && symbol !== namespaceSymbol);
  const conflict = (node: ts.Node): Pass => ({
    edits: [],
    findings: [
      {
        offset: node.getStart(sourceFile),
        kind: "ambiguous",
        message: `\`${namespace}\` is already declared here, so expression builders stay named imports.`,
      },
    ],
  });
  if (!existing && shadowed(declarations[0]!)) return conflict(declarations[0]!);

  const references = new Map<ts.Symbol, Edit[]>();
  const blocked = new Set<ts.Symbol>();
  const visit = (node: ts.Node): Pass | undefined => {
    if (ts.isIdentifier(node) && !ts.isImportSpecifier(node.parent)) {
      const { parent } = node;
      const shorthand = ts.isShorthandPropertyAssignment(parent) && parent.name === node;
      const exported = ts.isExportSpecifier(parent) && !parent.parent.parent.moduleSpecifier;
      const symbol = shorthand
        ? checker.getShorthandAssignmentValueSymbol(parent)
        : exported
          ? checker.getExportSpecifierLocalTargetSymbol(parent)
          : checker.getSymbolAtLocation(node);
      const candidate = symbol && candidates.get(symbol);
      if (symbol && candidate) {
        if (exported) {
          blocked.add(symbol);
          findings.push({
            offset: node.getStart(sourceFile),
            kind: "manual",
            message: `\`${node.text}\` is exported from this module, so it stays a named import.`,
          });
        } else {
          if (shadowed(node)) return conflict(node);
          const member = `${namespace}.${candidate.member}`;
          const edit = shorthand
            ? { start: node.getStart(sourceFile), end: node.end, text: `${node.text}: ${member}` }
            : { start: node.getStart(sourceFile), end: node.end, text: member };
          references.set(symbol, [...(references.get(symbol) ?? []), edit]);
        }
      }
    }
    return ts.forEachChild(node, visit);
  };
  const stopped = visit(sourceFile);
  if (stopped) return stopped;

  const migrated = new Set<ts.ImportSpecifier>();
  for (const [symbol, uses] of references) {
    if (blocked.has(symbol)) continue;
    migrated.add(candidates.get(symbol)!.specifier);
    edits.push(...uses);
  }
  if (migrated.size === 0) return { edits, findings };

  let addNamespace = !existing;
  for (const declaration of declarations) {
    const list = declaration.importClause.namedBindings;
    if (!list.elements.some((element) => migrated.has(element))) continue;
    const kept = list.elements
      .filter((element) => !migrated.has(element))
      .map((element) => element.getText(sourceFile));
    if (addNamespace) {
      kept.push(`expressions as ${namespaceName}`);
      addNamespace = false;
    }
    if (kept.length > 0 || declaration.importClause.name) {
      edits.push(replaceList(text, sourceFile, declaration, list, kept));
    } else {
      const end = text[declaration.end] === "\n" ? declaration.end + 1 : declaration.end;
      edits.push({ start: declaration.getStart(sourceFile), end, text: "" });
    }
  }
  return { edits, findings };
}

/** Reports what a migration can't rewrite: `assetSource` and `asset:` or `lumen:` strings in code. */
function reportReferences(fileName: string, text: string): Pass {
  const { sourceFile, checker } = parse(fileName, text);
  const findings: PassFinding[] = [];

  const assetSource = new Set<ts.Symbol>();
  for (const statement of sourceFile.statements) {
    if (!ts.isImportDeclaration(statement) || moduleName(statement) !== sdkModule) continue;
    const bindings = statement.importClause?.namedBindings;
    if (!bindings || !ts.isNamedImports(bindings)) continue;
    for (const element of bindings.elements) {
      const symbol = checker.getSymbolAtLocation(element.name);
      if ((element.propertyName ?? element.name).text === "assetSource" && symbol) {
        assetSource.add(symbol);
      }
    }
  }

  const visit = (node: ts.Node) => {
    if (
      ts.isIdentifier(node) &&
      !ts.isImportSpecifier(node.parent) &&
      assetSource.has(checker.getSymbolAtLocation(node)!)
    ) {
      findings.push({
        offset: node.getStart(sourceFile),
        kind: "manual",
        message:
          "`assetSource` writes `asset:<id>` into the composition. Use a plain name there and pass `assets: { <name>: upload }` to `render` or `check`.",
      });
    } else if (ts.isStringLiteralLike(node) || ts.isTemplateHead(node)) {
      const value = node.text;
      if (referencePrefix.test(value)) {
        findings.push({
          offset: node.getStart(sourceFile),
          kind: "manual",
          message: `\`${value.match(referencePrefix)![0]}\` reference in code: use a plain name and bind it with \`assets\` in \`render\` or \`check\`.`,
        });
      } else if (value.startsWith("=") && /(asset|lumen):/.test(value)) {
        findings.push({
          offset: node.getStart(sourceFile),
          kind: "dynamic",
          message: "Expression names media by `asset:` or `lumen:`; it is left as it is.",
        });
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return { edits: [], findings };
}

/** Replaces a statement's named import or export list. */
function replaceList(
  text: string,
  sourceFile: ts.SourceFile,
  statement: ts.Statement,
  list: ts.NamedImports | ts.NamedExports,
  elements: readonly string[],
): Edit {
  const start = list.getStart(sourceFile);
  const head = text.slice(statement.getStart(sourceFile), start);
  const tail = text.slice(list.end, statement.end);
  return { start, end: list.end, text: namedList(head, elements, tail) };
}

/** A named list on one line when its statement fits in 100 columns, as the repository's formatter prints it, otherwise one per line. */
function namedList(head: string, elements: readonly string[], tail: string): string {
  const line = `{ ${elements.join(", ")} }`;
  return (head + line + tail).length <= 100 || head.includes("\n")
    ? line
    : `{\n  ${elements.join(",\n  ")},\n}`;
}

function moduleName(statement: ts.ImportDeclaration | ts.ExportDeclaration): string | undefined {
  const specifier = statement.moduleSpecifier;
  return specifier && ts.isStringLiteral(specifier) ? specifier.text : undefined;
}

function parse(fileName: string, text: string) {
  const name = `/source${path.extname(fileName) || ".ts"}`;
  const sourceFile = ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true);
  const options: ts.CompilerOptions = {
    noResolve: true,
    noLib: true,
    allowJs: true,
    noEmit: true,
    types: [],
  };
  const host = ts.createCompilerHost(options, true);
  host.getSourceFile = (file) => (file === name ? sourceFile : undefined);
  host.fileExists = (file) => file === name;
  host.readFile = (file) => (file === name ? text : undefined);
  const program = ts.createProgram({ rootNames: [name], options, host });
  return { sourceFile, checker: program.getTypeChecker() };
}
