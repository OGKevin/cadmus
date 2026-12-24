import {
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  statSync,
} from "node:fs";
import { join, resolve } from "node:path";

const repoRoot = resolve(process.cwd(), "..");
const sourceRoot = join(repoRoot, "docs", "src");
const destinationRoot = join(
  process.cwd(),
  "public",
  "_shared",
  "guide-assets",
);

if (!existsSync(sourceRoot)) {
  throw new Error(`Guide source not found: ${sourceRoot}`);
}

rmSync(destinationRoot, { recursive: true, force: true });
mkdirSync(destinationRoot, { recursive: true });

function copyDirectory(source, destination) {
  mkdirSync(destination, { recursive: true });
  for (const name of readdirSync(source)) {
    const sourcePath = join(source, name);
    const destinationPath = join(destination, name);
    if (statSync(sourcePath).isDirectory()) {
      copyDirectory(sourcePath, destinationPath);
    } else if (!name.endsWith(".md")) {
      cpSync(sourcePath, destinationPath);
    }
  }
}

copyDirectory(sourceRoot, destinationRoot);
