/**
 * Runs at most one load at a time and always ends on the newest request: a
 * request made while a load is running replaces the one still waiting, so
 * images the user has already moved past are never decoded (DESIGN.md §6.1).
 */

/** What a superseded request resolves to. */
export const SKIPPED = Symbol('skipped');

interface Waiting<T, R> {
  target: T;
  resolve: (result: R | typeof SKIPPED) => void;
  reject: (error: unknown) => void;
}

export class LatestLoader<T, R> {
  readonly #load: (target: T) => Promise<R>;
  #running = false;
  #waiting: Waiting<T, R> | null = null;

  constructor(load: (target: T) => Promise<R>) {
    this.#load = load;
  }

  /** Resolves with the load's result, or `SKIPPED` if a newer request replaced this one first. */
  request(target: T): Promise<R | typeof SKIPPED> {
    return new Promise((resolve, reject) => {
      const request = { target, resolve, reject };
      if (this.#running) {
        this.#waiting?.resolve(SKIPPED);
        this.#waiting = request;
      } else {
        this.#run(request);
      }
    });
  }

  #run({ target, resolve, reject }: Waiting<T, R>): void {
    this.#running = true;
    this.#load(target)
      .then(resolve, reject)
      .finally(() => {
        this.#running = false;
        const next = this.#waiting;
        this.#waiting = null;
        if (next) this.#run(next);
      });
  }
}
