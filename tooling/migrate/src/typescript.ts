import path from "node:path";

import ts from "typescript";

import { applyEdits, mapOffset, position, type Edit, type Finding } from "./edits.js";
import { sdkModule, sharedModule, type Surface } from "./surface.js";

export interface SourceResult {
  readonly text: string;
  readonly findings: readonly Finding[];
  /** Whether the result imports `@lumiscia/lumen-shared`. */
  readonly importsShared: boolean;
}

type PendingFinding = Omit<Finding, "line" | "column"> & { offset: number };

const referencePrefix = /^(asset|lumen):/;

/** Migrates one JavaScript or TypeScript module. Findings point into the returned text. */
export function migrateSource(fileName: string, text: string, surface: Surface): SourceResult {
  const { sourceFile, checker } = parse(fileName, text);
  const edits: Edit[] = [];
  const pending: PendingFinding[] = [];
  moveAuthoringImports(sourceFile, surface, edits, pending);
  reportReferences(sourceFile, checker, pending);
  const output = applyEdits(text, edits);
  const findings = pending.map(({ offset, ...finding }) => ({
    ...position(output, mapOffset(edits, offset)),
    ...finding,
  }));
  const importsShared =
    edits.length > 0 ||
    sourceFile.statements.some(
      (statement) =>
        (ts.isImportDeclaration(statement) || ts.isExportDeclaration(statement)) &&
        moduleName(statement) === sharedModule,
    );
  return { text: output, findings, importsShared };
}

/** Splits imports and re-exports of `@lumiscia/lumen-sdk` so authoring names come from `@lumiscia/lumen-shared`. */
function moveAuthoringImports(
  sourceFile: ts.SourceFile,
  surface: Surface,
  edits: Edit[],
  findings: PendingFinding[],
): void {
  const text = sourceFile.text;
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
}

/** Report references that require manual bindings. */
function reportReferences(
  sourceFile: ts.SourceFile,
  checker: ts.TypeChecker,
  findings: PendingFinding[],
): void {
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
