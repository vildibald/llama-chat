import type { Mode } from "./models.ts";

/** What a message can begin with: `/video`, or `/` and the name of a skill. */
export interface Command {
  name: string;
  description: string;
  /** What gets the message then. */
  mode: Mode;
  /** The skill to load. */
  skill?: string;
}

interface Skill {
  name: string;
  description: string;
  usable: boolean;
}

/** Only what the user can use. */
export function commandsFor(modes: Mode[], skills: Skill[]): Command[] {
  const video: Command = {
    name: "video",
    description: "Make a video",
    mode: "video",
  };
  const own = modes.includes("video") ? [video] : [];
  if (!modes.includes("chat")) {
    return own;
  }
  // Nobody should get a skill where all others get a video.
  const free = skills.filter(
    ({ name, usable }) => usable && name !== video.name,
  );
  const loading = free.map(({ name, description }): Command => {
    return { name, description, mode: "chat", skill: name };
  });
  return [...own, ...loading];
}

/** The commands that a text can become. None if it is not the beginning of one. */
export function matching(commands: Command[], text: string): Command[] {
  const begun = /^\/(\S*)$/.exec(text)?.[1]?.toLowerCase();
  return begun === undefined
    ? []
    : commands.filter(({ name }) => name.startsWith(begun));
}

/** Takes the command from the beginning of a text. Null if there is none that exists. */
export function split(
  commands: Command[],
  text: string,
): { command: Command; rest: string } | null {
  const [, name, rest = ""] = /^\/(\S+)\s+([^]*)$/.exec(text) ?? [];
  // Phones like to begin with a capital letter.
  const command = commands.find((known) => known.name === name?.toLowerCase());
  return command ? { command, rest } : null;
}
