import * as api from "./api";
import type { Announcement } from "./api";

const EVERY = 60_000;

const version = (item: Announcement): string => `${item.id}.${item.updated_at}`;

/** The announcements at the top of the page. */
export class Board {
  items = $state.raw<Announcement[]>([]);
  /** What the user has closed here. A list that was asked for before may still contain it. */
  readonly #closed = new Set<string>();

  /**
   * Nobody has asked for this, so errors are silent. In particular, the end of the session must not
   * throw away what the user is writing.
   */
  async refresh(): Promise<void> {
    try {
      const items = await api.getAnnouncements();
      this.items = items.filter((item) => !this.#closed.has(version(item)));
    } catch {
      // The next time may work.
    }
  }

  async close(item: Announcement): Promise<void> {
    this.#closed.add(version(item));
    this.items = this.items.filter((other) => other !== item);
    try {
      await api.closeAnnouncement(item);
    } catch {
      // It comes back when the page is loaded again.
    }
  }

  /** Looks for news until the returned function is called. */
  watch(): () => void {
    const look = (): void => {
      if (document.visibilityState === "visible") {
        void this.refresh();
      }
    };
    look();
    const timer = setInterval(look, EVERY);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", look);
    };
  }
}
