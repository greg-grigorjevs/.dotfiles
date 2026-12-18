import { render } from "@opentui/solid";
import type { Database } from "bun:sqlite";
import type { HubConfig } from "../config.ts";
import { App } from "./App.tsx";

export async function runTui(db: Database, config: HubConfig): Promise<void> {
  await render(() => <App db={db} config={config} />, {
    exitOnCtrlC: false,
  });
}
