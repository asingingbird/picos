/**
 * The slideshow's timer. Each image stays for the configured time counted
 * from when it reaches the screen, so a slow decode never shortens it.
 */
export interface SlideshowOptions {
  /** Seconds each image stays on screen; read at every step, so a settings change applies at once. */
  seconds: () => number;
  /** Shows the next image, wrapping around at the end of the folder. */
  advance: () => Promise<void>;
}

export class Slideshow {
  playing = $state(false);
  paused = $state(false);

  #options: SlideshowOptions;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(options: SlideshowOptions) {
    this.#options = options;
  }

  start(): void {
    this.playing = true;
    this.paused = false;
    this.#schedule();
  }

  stop(): void {
    this.playing = false;
    this.paused = false;
    clearTimeout(this.#timer);
  }

  togglePause(): void {
    if (!this.playing) return;
    this.paused = !this.paused;
    if (this.paused) clearTimeout(this.#timer);
    else this.#schedule();
  }

  /** The image on screen changed; its time starts now. */
  shown(): void {
    if (this.playing && !this.paused) this.#schedule();
  }

  #schedule(): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#step(), this.#options.seconds() * 1000);
  }

  async #step(): Promise<void> {
    await this.#options.advance();
    // An image that never shows (a damaged file) must not stop the slideshow;
    // when it does show, `shown` restarts the time from that moment.
    if (this.playing && !this.paused) this.#schedule();
  }
}
