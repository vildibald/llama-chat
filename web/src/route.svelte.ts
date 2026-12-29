/** The address of the page, which is a conversation or a picture of the editor. */
class Route {
  path = $state(location.pathname);

  get isEditor(): boolean {
    return /^\/editor(\/|$)/.test(this.path);
  }

  go(path: string): void {
    if (path !== location.pathname) {
      history.pushState(null, "", path);
    }
    this.path = path;
  }

  /** Without a new entry in the history of the browser. */
  replace(path: string): void {
    history.replaceState(null, "", path);
    this.path = path;
  }

  /** After the user went back or forward. */
  read(): void {
    this.path = location.pathname;
  }
}

export const route = new Route();
