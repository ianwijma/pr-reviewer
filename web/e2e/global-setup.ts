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

  // AI: the fake CLIs, a findings file whose paths match the fake-github PRs (Row.tsx is in sandbox #1 and #2:
  // its hunk covers new lines 70-79), and a scenario file the fakes read on every run (see crates/testkit/src/ai.rs).
  const aiDir = fs.mkdtempSync(path.join(os.tmpdir(), "prr-e2e-ai-"));
  const findingsFile = path.join(aiDir, "findings.json");
  const scenarioFile = path.join(aiDir, "scenario");
  const rowPath = "web/src/pages/inbox/Row.tsx";
  fs.writeFileSync(
    findingsFile,
    JSON.stringify({
      summary: "The row change is small and mostly fine: one missing guard, one caller that drops the error, and no module docs.",
      concerns: ["Row markup and the repo label", "Inbox page wiring"],
      concern_files: [[rowPath], ["web/src/pages/inbox/InboxPage.tsx"]],
      intent: { verdict: "matches", note: "The diff does what the title says." },
      findings: [
        {
          path: rowPath,
          side: "RIGHT",
          start_line: 72,
          end_line: 73,
          severity: "high",
          category: "correctness",
          title: "Missing guard on the repo label",
          body: "The repo label is rendered before the PR is known to have one.",
          evidence: "<span className=\"repo\">",
          confidence: 0.9,
          related: [],
        },
        {
          path: rowPath,
          side: "RIGHT",
          start_line: 20,
          end_line: 21,
          severity: "medium",
          category: "error-handling",
          title: "Caller outside the diff ignores the new wrapper",
          body: "This code outside the diff still assumes the old title markup.",
          evidence: "pr.title",
          confidence: 0.7,
          related: [{ start_line: 72, end_line: 73 }],
        },
        {
          path: rowPath,
          side: "RIGHT",
          start_line: null,
          end_line: null,
          severity: "low",
          category: "docs",
          title: "Row component lacks documentation",
          body: "The file has no comment saying what a row shows.",
          evidence: "file start",
          confidence: 0.5,
          related: [],
        },
      ],
    }),
  );
  fs.writeFileSync(scenarioFile, "findings\n");

  const baseEnv = (home: string, cfg: string, github: string, extra: NodeJS.ProcessEnv): NodeJS.ProcessEnv => {
    const e: NodeJS.ProcessEnv = {
      ...process.env,
      ...(shots ? { HOME: home } : { PRR_CONFIG_DIR: cfg }),
      PRR_SECRETS: "file",
      PRR_GITHUB_API_URL: github,
      // The update check asks the fake (404: no release) and never the real GitHub (test-only variable, decision 196).
      PRR_RELEASES_API_URL: github,
      PRR_BITBUCKET_API_URL: fakeBbUrl,
      ...extra,
    };
    if (shots) {
      delete e.PRR_CONFIG_DIR;
      delete e.XDG_CONFIG_HOME;
    }
    return e;
  };
  // The first prr must not find the developer's real `claude` or `codex` (flow.spec expects "not installed").
  const env = baseEnv(root, configDir, fakeUrl, {
    PRR_CLAUDE_BIN: path.join(root, "no-such-claude"),
    PRR_CODEX_BIN: path.join(root, "no-such-codex"),
  });
  const prr = spawn(prrBin, ["--no-open"], { env, stdio: ["ignore", "pipe", "inherit"] });
  let appUrl: string;
  try {
    appUrl = await firstLine(prr, "prr");
  } catch (e) {
    fake.kill();
    fakeBb.kill();
    throw e;
  }

  // A second prr with its own fake GitHub for ai.spec.ts: it has the fake CLIs and its own state, so it neither
  // needs the first-run state of the flow spec nor changes what the other specs see (merges, drafts, accounts).
  const aiRoot = fs.mkdtempSync(path.join(os.tmpdir(), shots ? "prr-shots-ai-" : "prr-e2e-ai-prr-"));
  const aiConfig = shots ? path.join(aiRoot, ".config", "prr") : aiRoot;
  const aiFake = spawn(fakeBin, [], { stdio: ["ignore", "pipe", "inherit"] });
  const aiFakeUrl = await firstLine(aiFake, "fake-github (ai)");
  const aiEnv = baseEnv(aiRoot, aiConfig, aiFakeUrl, {
    PRR_CLAUDE_BIN: binary("PRR_CLAUDE_BIN", "fake-claude"),
    PRR_CODEX_BIN: binary("PRR_CODEX_BIN", "fake-codex"),
    PRR_FAKE_AI_FINDINGS_FILE: findingsFile,
    PRR_FAKE_AI_SCENARIO_FILE: scenarioFile,
  });
  const aiPrr = spawn(prrBin, ["--no-open"], { env: aiEnv, stdio: ["ignore", "pipe", "inherit"] });
  let aiUrl: string;
  try {
    aiUrl = await firstLine(aiPrr, "prr (ai)");
  } catch (e) {
    prr.kill();
    fake.kill();
    fakeBb.kill();
    aiFake.kill();
    throw e;
  }

  process.env.PRR_E2E_FAKE_BB = fakeBbUrl;
  process.env.PRR_E2E_URL = appUrl;
  process.env.PRR_E2E_CONFIG = configDir;
  process.env.PRR_E2E_FAKE = fakeUrl;
  process.env.PRR_E2E_AI_URL = aiUrl;
  process.env.PRR_E2E_AI_CONFIG = aiConfig;
  process.env.PRR_E2E_AI_FAKE = aiFakeUrl;
  process.env.PRR_E2E_AI_SCENARIO_FILE = scenarioFile;

  return async () => {
    spawnSync(prrBin, ["stop"], { env, stdio: "ignore" });
    spawnSync(prrBin, ["stop"], { env: aiEnv, stdio: "ignore" });
    prr.kill();
    aiPrr.kill();
    fake.kill();
    aiFake.kill();
    fakeBb.kill();
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(aiRoot, { recursive: true, force: true });
    fs.rmSync(aiDir, { recursive: true, force: true });
  };
}
