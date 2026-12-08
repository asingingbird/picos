/** The operating system, injected by the Rust side before any script runs. */
export type Platform = 'macos' | 'windows' | 'linux';

declare global {
  interface Window {
    /** `ai`: OCR can be downloaded here (`ai::offered`, DESIGN.md §6.8). */
    __PICOS__?: { platform: Platform; ai: boolean };
  }
}

export const platform: Platform = window.__PICOS__?.platform ?? 'linux';
export const isMac = platform === 'macos';
/** Linux only: macOS keeps its traffic lights and Windows its native title bar. */
export const drawsCaptionButtons = platform === 'linux';
/**
 * Whether OCR is offered: the model mirror has ONNX Runtime for this OS and
 * processor (not Intel Macs, nor macOS before 14). Hidden entirely otherwise.
 */
export const offersOcr = window.__PICOS__?.ai ?? false;
