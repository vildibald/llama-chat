/** When an announcement is visible, in Unix milliseconds. */
export interface Schedule {
  /** Null: at once. */
  starts_at: number | null;
  /** Null: until it is deleted. */
  ends_at: number | null;
}

export type State = "planned" | "visible" | "over";

export function stateOf({ starts_at, ends_at }: Schedule, now: number): State {
  if (ends_at !== null && ends_at <= now) {
    return "over";
  }
  return starts_at !== null && starts_at > now ? "planned" : "visible";
}

const pad = (number: number, length = 2): string =>
  String(number).padStart(length, "0");

/** The value of an input for a date and a time, in the time zone of the browser. */
export function toField(time: number | null): string {
  if (time === null) {
    return "";
  }
  const at = new Date(time);
  const day = `${pad(at.getFullYear(), 4)}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
  return `${day}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

export function fromField(value: string): number | null {
  // Without a zone, the browser takes its own.
  const time = value === "" ? NaN : new Date(value).getTime();
  return Number.isNaN(time) ? null : time;
}
