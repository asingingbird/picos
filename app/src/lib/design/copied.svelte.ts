/** How long a copy button shows its check, as buddy's `CopyButton` does. */
export const COPIED_MS = 1500;

/**
 * Which of a component's copy buttons just copied (DESIGN.md §7.4): that
 * one shows a green check in place of its icon for `COPIED_MS`, then its
 * icon again. A later copy moves the check and starts the time over.
 * Create it while the component initializes; the time stops when the
 * component goes away.
 */
export class Copied<Key> {
  #key = $state<Key | null>(null);
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    $effect(() => () => clearTimeout(this.#timer));
  }

  is(key: Key): boolean {
    return this.#key === key;
  }

  show(key: Key): void {
    clearTimeout(this.#timer);
    this.#key = key;
    this.#timer = setTimeout(() => (this.#key = null), COPIED_MS);
  }
}
