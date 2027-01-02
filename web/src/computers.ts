/** What a user has to do on a computer, see docs/computers.md. */

const RELEASE =
  "https://github.com/vildibald/llama-chat/releases/latest/download";

/** How to get the app that does all this itself. */
export const DESKTOP =
  "https://github.com/vildibald/llama-chat/blob/main/docs/desktop.md";

export type System = "linux" | "linux-arm" | "windows" | "macos";

/** The name for the user, and the end of the file. */
export const systems: Record<System, { name: string; file: string }> = {
  linux: { name: "Linux (x86-64)", file: "linux-x86_64" },
  "linux-arm": { name: "Linux (ARM)", file: "linux-arm64" },
  windows: { name: "Windows", file: "windows-x86_64.exe" },
  macos: { name: "macOS (Apple Silicon)", file: "macos-arm64" },
};

/** The most likely one. The user can choose another one. */
export function guessSystem(agent: string): System {
  if (/windows/i.test(agent)) {
    return "windows";
  }
  if (/macintosh|mac os x/i.test(agent)) {
    return "macos";
  }
  return /linux (aarch64|arm)/i.test(agent) ? "linux-arm" : "linux";
}

export interface Steps {
  file: string;
  link: string;
  /** Makes the download a program and connects the computer. */
  pair: string;
  add: string;
  run: string;
}

export function stepsFor(system: System, origin: string, code: string): Steps {
  const file = `llama-chat-connect-${systems[system].file}`;
  const isWindows = system === "windows";
  const program = `${isWindows ? ".\\" : "./"}${file}`;
  const pair = `${program} pair ${origin} ${code}`;
  return {
    file,
    link: `${RELEASE}/${file}`,
    pair: isWindows ? pair : `chmod +x ${file}\n${pair}`,
    add: `${program} add blender -- uvx mcp-for-blender`,
    run: `${program} run`,
  };
}
