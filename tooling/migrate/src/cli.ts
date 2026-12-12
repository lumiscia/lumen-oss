import { existsSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { migrateFiles } from "./run.js";

const usage = `Usage: migrate [--write] [--expressions] <file or directory>...

Moves authoring imports from @lumiscia/lumen-sdk to @lumiscia/lumen-shared and rewrites
asset:<id> and lumen:<id> references in JSON compositions to names bound to the same media.
Without --write it only reports.

  --write        Write the changes.
  --expressions  Also use \`expressions as e\` with engine names, as \`e.text_width(title)\`.`;

const args = process.argv.slice(2);
if (args[0] === "--") args.shift();
const { values, positionals } = parseArgs({
  args,
  allowPositionals: true,
  options: {
    write: { type: "boolean", default: false },
    expressions: { type: "boolean", default: false },
    help: { type: "boolean", short: "h", default: false },
  },
});

if (values.help || positionals.length === 0) {
  console.log(usage);
  process.exit(values.help ? 0 : 2);
}

// Under `pnpm --filter`, paths are relative to where pnpm was run.
const base = process.env.INIT_CWD ?? process.cwd();
const relative = (file: string) => path.relative(base, file) || file;
const paths = positionals.map((entry) => path.resolve(base, entry));
const missing = paths.find((entry) => !existsSync(entry));
if (missing) {
  console.error(`No such file or directory: ${missing}`);
  process.exit(2);
}
const { changed, findings } = migrateFiles(paths, values);

for (const file of changed) {
  console.log(`${values.write ? "migrated" : "would migrate"} ${relative(file)}`);
}
for (const finding of findings) {
  console.log(
    `${relative(finding.file)}:${finding.line}:${finding.column} ${finding.kind}: ${finding.message}`,
  );
}
const verb = values.write ? "changed" : "to change";
console.log(`${changed.length} files ${verb}, ${findings.length} to review.`);
