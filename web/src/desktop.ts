/** The desktop app around the page, see desktop/src/commands.rs. A browser does not have it. */

export type Status = "starting" | "connected" | "waiting" | "refused";

/** An MCP server on this computer. */
export interface LocalServer {
  name: string;
  /** The program that it starts, or the host of its address. */
  about: string;
  disabled: boolean;
  /** Null if it does not run. */
  status: Status | null;
  /** Why it waits or was refused. */
  reason: string;
}

export interface LocalState {
  version: number;
  /** The name of this computer, if it was connected to this server. */
  computer: string | null;
  problem: string | null;
  servers: LocalServer[];
  /** Whether models can use the screen, the mouse and the keyboard. An older app does not say it,
   * and null is until the app knows it. */
  control?: Control | null;
}

export interface Control {
  enabled: boolean;
  /** Why it is not possible on this computer. */
  obstacle: string | null;
}

/** With a command or a URL. */
export interface NewServer {
  name: string;
  url?: string;
  command?: string;
  args?: string[];
  env?: Record<string, string>;
}

/** What the page gets its session with after the browser has logged in. */
export interface Made {
  code: string;
  verifier: string;
}

type Invoke = (command: string, input?: object) => Promise<unknown>;

declare global {
  interface Window {
    __TAURI__?: { core: { invoke: Invoke } };
  }
}

/** Of the app that this page knows. */
const VERSION = 1;

const invoke = globalThis.window?.__TAURI__?.core.invoke;

export const isDesktop = invoke !== undefined;

/** The app rejects with a text for the user, or with a code. */
async function call(command: string, input?: object): Promise<unknown> {
  if (!invoke) {
    throw new Error("not in the app");
  }
  return await invoke(command, input);
}

export async function getState(): Promise<LocalState> {
  const state = (await call("state")) as LocalState;
  if (state.version !== VERSION) {
    throw "This version of the app does not fit to the server. Install the current one.";
  }
  return state;
}

export async function pair(code: string): Promise<void> {
  await call("pair", { code });
}

/** False if the user does not allow it. */
export async function addServer(server: NewServer): Promise<boolean> {
  return (await call("add_server", { server })) as boolean;
}

export async function removeServer(name: string): Promise<void> {
  await call("remove_server", { name });
}

export async function setDisabled(
  name: string,
  disabled: boolean,
): Promise<void> {
  await call("set_disabled", { name, disabled });
}

/** False if the user does not allow it. */
export async function setControl(enabled: boolean): Promise<boolean> {
  return (await call("set_control", { enabled })) as boolean;
}

/** The window is hidden while a model controls the computer. An older app does not know this. */
export async function showWindow(): Promise<void> {
  await call("show_window").catch(() => undefined);
}

/** Opens the browser of the user, and waits until they have logged in there. */
export async function loginWithBrowser(): Promise<Made> {
  return (await call("login")) as Made;
}

/** The app starts again and asks for another address. */
export async function changeServer(): Promise<void> {
  await call("change_server");
}

/** Takes a command line apart as a shell does, without everything else that a shell can do. Null if
 * a quote has no end. */
export function splitCommand(line: string): string[] | null {
  const parts: string[] = [];
  let part: string | null = null;
  let quote = "";
  for (let at = 0; at < line.length; at++) {
    const c = line.charAt(at);
    const next = line.charAt(at + 1);
    if (c === "\\" && quote !== "'" && next) {
      // In double quotes, it only stands before these.
      const isEscape = quote === "" || next === '"' || next === "\\";
      part = (part ?? "") + (isEscape ? next : c + next);
      at++;
    } else if (quote) {
      if (c === quote) {
        quote = "";
      } else {
        part += c;
      }
    } else if (c === "'" || c === '"') {
      quote = c;
      part ??= "";
    } else if (/\s/.test(c)) {
      if (part !== null) {
        parts.push(part);
      }
      part = null;
    } else {
      part = (part ?? "") + c;
    }
  }
  if (quote) {
    return null;
  }
  return part === null ? parts : [...parts, part];
}

/** Lines such as NAME=value. Null if one is not. */
export function readVariables(text: string): Record<string, string> | null {
  const variables: Record<string, string> = {};
  for (const line of text.split("\n").filter((line) => line.trim())) {
    const at = line.indexOf("=");
    const name = line.slice(0, at).trim();
    if (at < 0 || !name) {
      return null;
    }
    variables[name] = line.slice(at + 1).trim();
  }
  return variables;
}
