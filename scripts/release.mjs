#!/usr/bin/env node
/**
 * Cut a signed release so installed copies can update through the Tauri
 * updater. Usage:
 *
 *   npm run release -- 0.1.2
 *   npm run release -- patch        (or minor / major)
 *   npm run release -- 0.1.2 --dry-run
 *
 * The script syncs every version file, runs the checks, commits the bump,
 * creates tag v<version> and pushes both. The tag push starts
 * .github/workflows/release.yml, which builds the signed installer plus
 * latest.json for the updater endpoint in src-tauri/tauri.conf.json.
 *
 * Flags:
 *   --dry-run       Show the files and version that would change, then stop.
 *   --skip-checks   Skip build and tests before committing.
 *   --no-push       Commit and tag locally; do not push the branch or tag.
 *   --allow-dirty   Allow uncommitted changes in the working tree.
 */

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const flags = new Set(args.filter((arg) => arg.startsWith("--")));
const positional = args.filter((arg) => !arg.startsWith("--"));

const knownFlags = new Set([
  "--dry-run",
  "--skip-checks",
  "--no-push",
  "--allow-dirty",
  "--help",
  "-h",
]);
for (const flag of flags) {
  if (!knownFlags.has(flag)) fail(`Unknown flag ${flag}`);
}
if (flags.has("--help") || flags.has("-h") || positional.length === 0) {
  console.log(
    [
      "Usage: npm run release -- <version|patch|minor|major> [flags]",
      "",
      "Flags: --dry-run, --skip-checks, --no-push, --allow-dirty",
    ].join("\n"),
  );
  process.exit(positional.length === 0 && !flags.has("--help") && !flags.has("-h") ? 1 : 0);
}

const dryRun = flags.has("--dry-run");

function fail(message) {
  console.error(`\n[release] ${message}`);
  process.exit(1);
}

function run(command, commandArgs) {
  execFileSync(command, commandArgs, {
    cwd: root,
    stdio: "inherit",
    shell: process.platform === "win32" && (command === "npm" || command === "npx"),
  });
}

function capture(command, commandArgs) {
  return execFileSync(command, commandArgs, {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

function parseVersion(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!match) fail(`Invalid version "${version}" (expected x.y.z)`);
  return match.slice(1, 4).map(Number);
}

function formatVersion(parts) {
  return parts.join(".");
}

function bumpVersion(current, spec) {
  const [major, minor, patch] = parseVersion(current);
  if (spec === "major") return formatVersion([major + 1, 0, 0]);
  if (spec === "minor") return formatVersion([major, minor + 1, 0]);
  if (spec === "patch") return formatVersion([major, minor, patch + 1]);
  parseVersion(spec);
  return spec;
}

function compareVersions(a, b) {
  const left = parseVersion(a);
  const right = parseVersion(b);
  for (let index = 0; index < 3; index += 1) {
    if (left[index] !== right[index]) return left[index] - right[index];
  }
  return 0;
}

function read(relativePath) {
  return readFileSync(path.join(root, relativePath), "utf8");
}

function replaceOnce(source, pattern, replacement, label) {
  let seen = 0;
  const next = source.replace(pattern, (...match) => {
    seen += 1;
    return typeof replacement === "function" ? replacement(...match) : replacement;
  });
  if (seen !== 1) fail(`Expected exactly one ${label} match, found ${seen}`);
  return next;
}

const packagePath = "package.json";
const lockPath = "package-lock.json";
const tauriConfigPath = "src-tauri/tauri.conf.json";
const cargoTomlPath = "src-tauri/Cargo.toml";
const cargoLockPath = "src-tauri/Cargo.lock";

const packageJson = JSON.parse(read(packagePath));
const currentVersion = packageJson.version;
parseVersion(currentVersion);
const nextVersion = bumpVersion(currentVersion, positional[0]);
if (compareVersions(nextVersion, currentVersion) <= 0) {
  fail(`New version ${nextVersion} must be greater than current version ${currentVersion}`);
}
const tag = `v${nextVersion}`;

if (!flags.has("--allow-dirty")) {
  const dirty = capture("git", ["status", "--porcelain"]);
  if (dirty) {
    fail(
      "Working tree is not clean. Commit or stash your changes first, or pass --allow-dirty.",
    );
  }
}

let tagExists = true;
try {
  capture("git", ["rev-parse", "-q", "--verify", `refs/tags/${tag}`]);
} catch {
  tagExists = false;
}
if (tagExists) fail(`Tag ${tag} already exists. Choose a newer version.`);

const branch = capture("git", ["symbolic-ref", "--quiet", "--short", "HEAD"]);
if (!branch && !flags.has("--no-push")) {
  fail("HEAD is detached. Check out a branch before releasing, or pass --no-push.");
}

const updates = [];

function stageUpdate(relativePath, transform) {
  const before = read(relativePath);
  const after = transform(before);
  if (after === before) fail(`No version change found in ${relativePath}`);
  updates.push({ relativePath, before, after });
}

stageUpdate(packagePath, (source) => {
  const updated = replaceOnce(
    source,
    /("version"\s*:\s*")[^"]+(")/,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${packagePath} version`,
  );
  if (JSON.parse(updated).version !== nextVersion) fail(`Failed to update ${packagePath}`);
  return updated;
});

stageUpdate(lockPath, (source) => {
  let updated = replaceOnce(
    source,
    /("version"\s*:\s*")[^"]+(")/,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${lockPath} top-level version`,
  );
  updated = replaceOnce(
    updated,
    /("packages"\s*:\s*\{\s*""\s*:\s*\{[\s\S]*?"version"\s*:\s*")[^"]+(")/,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${lockPath} root package version`,
  );
  const parsed = JSON.parse(updated);
  if (parsed.version !== nextVersion || parsed.packages?.[""]?.version !== nextVersion) {
    fail(`Failed to update ${lockPath}`);
  }
  return updated;
});

stageUpdate(tauriConfigPath, (source) => {
  const updated = replaceOnce(
    source,
    /("version"\s*:\s*")[^"]+(")/,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${tauriConfigPath} version`,
  );
  if (JSON.parse(updated).version !== nextVersion) fail(`Failed to update ${tauriConfigPath}`);
  return updated;
});

stageUpdate(cargoTomlPath, (source) => {
  const updated = replaceOnce(
    source,
    /(\[package\][\s\S]*?^version\s*=\s*")[^"]+(")/m,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${cargoTomlPath} [package] version`,
  );
  const packageSection = updated.match(/\[package\][\s\S]*?(?=\n\[|$)/)?.[0] ?? "";
  if (!packageSection.includes(`version = "${nextVersion}"`)) {
    fail(`Failed to update ${cargoTomlPath}`);
  }
  return updated;
});

stageUpdate(cargoLockPath, (source) => {
  return replaceOnce(
    source,
    /(\[\[package\]\]\r?\nname = "miro"\r?\nversion = ")[^"]+(")/,
    (_match, open, close) => `${open}${nextVersion}${close}`,
    `${cargoLockPath} miro package version`,
  );
});

console.log(`\n[release] ${currentVersion} -> ${nextVersion} (${tag})`);
for (const { relativePath } of updates) console.log(`  update ${relativePath}`);

if (dryRun) {
  console.log("[release] Dry run only; no files written.");
  process.exit(0);
}

for (const { relativePath, after } of updates) {
  writeFileSync(path.join(root, relativePath), after, "utf8");
}

if (!flags.has("--skip-checks")) {
  console.log("\n[release] Running checks...");
  run("npm", ["run", "build"]);
  run("npm", ["run", "test:layouts"]);
  run("npm", ["run", "test:daysheet"]);
  run("cargo", ["test", "--lib", "--quiet", "--manifest-path", cargoTomlPath]);
}

const files = updates.map(({ relativePath }) => relativePath);
run("git", ["add", ...files]);
run("git", ["commit", "-m", `chore(release): ${tag}`]);
run("git", ["tag", "-a", tag, "-m", tag]);

if (flags.has("--no-push")) {
  console.log(
    `\n[release] Committed and tagged ${tag}. Push to publish:\n  git push origin ${branch}\n  git push origin ${tag}`,
  );
  process.exit(0);
}

console.log(`\n[release] Pushing ${branch} and ${tag}...`);
run("git", ["push", "origin", branch]);
run("git", ["push", "origin", tag]);
console.log(
  `\n[release] Pushed ${tag}. GitHub Actions will build and publish the signed release.\n` +
    "https://github.com/Soumyaranjan-p/Miro2/actions/workflows/release.yml",
);
