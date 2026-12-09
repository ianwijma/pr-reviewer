import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";

// CI builds first. Locally run `cargo build -p prr-cli -p prr-testkit` and `pnpm -C web build`.
const root = path.resolve(import.meta.dirname, "..", "..");

function binary(envName: string, name: string): string {
  const p = process.env[envName] ?? path.join(root, "target", "debug", name);
  if (!fs.existsSync(p)) {
    throw new Error(`e2e: ${name} not found at ${p}. Build it (cargo build -p prr-cli -p prr-testkit) or set ${envName}.`);
  }
  return p;
}

/** Resolve with the first stdout line of a child, or reject when it exits first. */
function firstLine(child: ChildProcess, what: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const rl = readline.createInterface({ input: child.stdout! });
    const timer = setTimeout(() => reject(new Error(`e2e: ${what} printed no URL in 20 s`)), 20_000);
    rl.once("line", (line) => {
      clearTimeout(timer);
      resolve(line.trim());
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`e2e: ${what} exited early (code ${code})`));
    });
  });
}

export default async function globalSetup(): Promise<() => Promise<void>> {
  const prrBin = binary("PRR_BIN", "prr");
  const fakeBin = binary("FAKE_GITHUB_BIN", "fake-github");
  // Screenshot runs show the themes folder path on screen, so give the server a throwaway HOME and let it
  // pick `$HOME/.config/prr` itself: the path then ends in the familiar `/.config/prr/themes`.
  const shots = !!process.env.SHOTS;
  const root = fs.mkdtempSync(path.join(os.tmpdir(), shots ? "prr-shots-" : "prr-e2e-"));
  const configDir = shots ? path.join(root, ".config", "prr") : root;

  const fake = spawn(fakeBin, [], { stdio: ["ignore", "pipe", "inherit"] });
  const fakeUrl = await firstLine(fake, "fake-github");

  const fakeBb = spawn(binary("FAKE_BITBUCKET_BIN", "fake-bitbucket"), [], { stdio: ["ignore", "pipe", "inherit"] });
  let fakeBbUrl: string;
  try {
    fakeBbUrl = await firstLine(fakeBb, "fake-bitbucket");
  } catch (e) {
    fake.kill();
    throw e;
  }

  const env: NodeJS.ProcessEnv = {
    ...process.env,
    ...(shots ? { HOME: root } : { PRR_CONFIG_DIR: configDir }),
    PRR_SECRETS: "file",
    PRR_GITHUB_API_URL: fakeUrl,
    PRR_BITBUCKET_API_URL: fakeBbUrl,
  };
  if (shots) {
    delete env.PRR_CONFIG_DIR;
    delete env.XDG_CONFIG_HOME;
  }
  const prr = spawn(prrBin, ["--no-open"], { env, stdio: ["ignore", "pipe", "inherit"] });
  let appUrl: string;
  try {
    appUrl = await firstLine(prr, "prr");
  } catch (e) {
    fake.kill();
    fakeBb.kill();
    throw e;
  }

  process.env.PRR_E2E_FAKE_BB = fakeBbUrl;
  process.env.PRR_E2E_URL = appUrl;
  process.env.PRR_E2E_CONFIG = configDir;
  process.env.PRR_E2E_FAKE = fakeUrl;

  return async () => {
    spawnSync(prrBin, ["stop"], { env, stdio: "ignore" });
    prr.kill();
    fake.kill();
    fakeBb.kill();
    fs.rmSync(root, { recursive: true, force: true });
  };
}
