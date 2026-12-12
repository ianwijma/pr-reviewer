// Run: node --test scripts/release/*.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync, mkdirSync, cpSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { cargoVersion, compare, gt, inc, nextVersion, parse } from "../next-version.mjs";
import { setVersion } from "./set-version.mjs";

const rows = [
  // current, bump, type, id, expected
  ["1.2.3", "patch", "release", undefined, "1.2.4"],
  ["1.2.3", "minor", "release", undefined, "1.3.0"],
  ["1.2.3", "major", "release", undefined, "2.0.0"],
  ["1.2.3", "minor", "prerelease", undefined, "1.3.0-rc.0"],
  ["1.3.0-rc.0", "minor", "prerelease", undefined, "1.3.0-rc.1"],
  ["1.3.0-rc.9", "minor", "prerelease", undefined, "1.3.0-rc.10"],
  ["1.3.0-rc.1", "minor", "release", undefined, "1.3.0"],
  ["1.3.0-rc.1", "major", "prerelease", undefined, "2.0.0-rc.0"],
  ["1.2.3", "minor", "prerelease", "beta", "1.3.0-beta.0"],
  ["1.3.0-beta.2", "minor", "prerelease", "rc", "1.3.0-rc.0"],
  // Decision 199: the first release is v0.1.0 from the workspace version 0.0.1.
  ["0.0.1", "minor", "release", undefined, "0.1.0"],
  ["0.0.1", "minor", "prerelease", undefined, "0.1.0-rc.0"],
  ["0.1.0-rc.1", "minor", "release", undefined, "0.1.0"],
];

for (const [cur, bump, type, id, want] of rows) {
  test(`${cur} + ${bump} ${type}${id ? ` (${id})` : ""} -> ${want}`, () => assert.equal(nextVersion(cur, bump, type, id), want));
}

test("an identifier that sorts before the current one is refused", () => {
  assert.throws(() => nextVersion("1.3.0-rc.2", "minor", "prerelease", "beta"), /not newer/);
});

test("bad input is refused", () => {
  assert.throws(() => nextVersion("nope", "patch", "release"), /not a valid semver/);
  assert.throws(() => nextVersion("1.2.3", "huge", "release"), /Unknown version bump/);
  assert.throws(() => nextVersion("1.2.3", "patch", "stable"), /Unknown release type/);
  assert.throws(() => nextVersion("1.2.3", "patch", "prerelease", "r c"), /letters, digits/);
  assert.throws(() => nextVersion("1.2.3", "patch", "prerelease", "01"), /not valid/);
});

test("semver order", () => {
  const order = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.1", "2.0.0"];
  for (let i = 0; i < order.length - 1; i++) assert.equal(compare(order[i], order[i + 1]), -1, `${order[i]} < ${order[i + 1]}`);
  assert.ok(gt("0.10.0", "0.9.0") && gt("0.5.0", "0.5.0-rc.1"));
  assert.equal(parse("1.0"), null);
  assert.equal(inc("1.2.3", "minor"), "1.3.0");
});

const TOML = `[workspace]\nmembers = ["crates/*"]\n\n[workspace.package]\nversion = "0.0.1"\nedition = "2024"\n\n[workspace.dependencies]\nfoo = { version = "1" }\n`;
const LOCK = `version = 4\n\n[[package]]\nname = "prr-cli"\nversion = "0.0.1"\n\n[[package]]\nname = "prr-core"\nversion = "0.0.1"\n\n[[package]]\nname = "semver"\nversion = "0.0.1"\n`;

test("Cargo.toml version is read from [workspace.package] only", () => {
  assert.equal(cargoVersion(TOML), "0.0.1");
  assert.throws(() => cargoVersion('[package]\nversion = "1.0.0"\n'));
});

test("set-version changes Cargo.toml and every prr-* entry of Cargo.lock, nothing else", () => {
  const out = setVersion("0.1.0", TOML, LOCK);
  assert.equal(cargoVersion(out.toml), "0.1.0");
  assert.match(out.toml, /foo = \{ version = "1" \}/);
  assert.match(out.lock, /name = "prr-cli"\nversion = "0.1.0"/);
  assert.match(out.lock, /name = "prr-core"\nversion = "0.1.0"/);
  assert.match(out.lock, /name = "semver"\nversion = "0.0.1"/);
  assert.throws(() => setVersion("nope", TOML, LOCK), /not a valid/);
  assert.throws(() => setVersion("1.0.0", TOML, "version = 4\n"), /Cargo.lock/);
});

test("the command line prints the next version and `gt` sets the exit code", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "prr-nv-"));
  mkdirSync(path.join(dir, "scripts"));
  // the script reads ../Cargo.toml relative to itself: copy it next to a fake Cargo.toml
  cpSync(path.join(import.meta.dirname, "..", "next-version.mjs"), path.join(dir, "scripts", "next-version.mjs"));
  writeFileSync(path.join(dir, "Cargo.toml"), TOML);
  const run = (...a) => execFileSync("node", [path.join(dir, "scripts", "next-version.mjs"), ...a], { encoding: "utf8" }).trim();
  assert.equal(run("minor", "release"), "0.1.0");
  assert.equal(run("minor", "prerelease", "rc"), "0.1.0-rc.0");
  assert.throws(() => run("gt", "0.5.0", "0.5.0"));
  run("gt", "0.5.1", "0.5.0");
  assert.equal(readFileSync(path.join(dir, "Cargo.toml"), "utf8"), TOML);
});
