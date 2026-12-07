/** The operating system, injected by the Rust side before any script runs. */
export type Platform = 'macos' | 'windows' | 'linux';

declare global {
  interface Window {
    __PICOS__?: { platform: Platform };
  }
}

export const platform: Platform = window.__PICOS__?.platform ?? 'linux';
export const isMac = platform === 'macos';
/** Linux only: macOS keeps its traffic lights and Windows its native title bar. */
export const drawsCaptionButtons = platform === 'linux';
