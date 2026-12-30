/** What a message can begin with: `/` and the name of a skill, which it loads. */
export interface Command {
  name: string;
  description: string;
}

/** Only what the user can use. */
export const commandsFor = (
  skills: (Command & { usable: boolean })[],
): Command[] =>
  skills
    .filter(({ usable }) => usable)
    .map(({ name, description }) => ({ name, description }));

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
