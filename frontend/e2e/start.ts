import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
export default async function setup() {
  const origin = "http://127.0.0.1:8096";
  const backend = resolve("../backend");
  const child = spawn(
    join(
      backend,
      "target",
      "debug",
      process.platform === "win32" ? "maggot-collect.exe" : "maggot-collect",
    ),
    [],
    {
      cwd: backend,
      windowsHide: true,
      stdio: ["ignore", "pipe", "inherit"],
      env: {
        ...process.env,
        COLLECT_DEV: "1",
        COLLECT_ORIGIN: origin,
        COLLECT_DATA: mkdtempSync(join(tmpdir(), "mc-browser-")),
      },
    },
  );
  const stop = async () => {
    if (child.exitCode === null) {
      const closed = once(child, "exit");
      child.kill();
      await closed;
    }
  };
  try {
    await once(child, "spawn");
    for (let i = 0; i < 70; i++) {
      await delay(100);
      if (child.exitCode !== null)
        throw Error("Isolated service could not start");
      const res = await fetch(origin + "/api/me").catch(() => null);
      if (res?.ok && (await res.json()).dev) return stop;
    }
    throw Error("No debug server available");
  } catch (e) {
    if (child.pid !== undefined) await stop();
    throw e;
  }
}
