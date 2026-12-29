/** The operating system, injected by the Rust side before any script runs. */
export type Platform = 'macos' | 'windows' | 'linux';

declare global {
  interface Window {
    /**
     * `ai`: OCR can be downloaded here (`ai::offered`, DESIGN.md §6.8);
     * `upscale`: AI upscale can (`upscale::offered`); `reduceMotion`
     * (macOS only): the OS's Reduce motion setting when the window opened
     * (`lib/motion.ts`).
     */
    __PICOS__?: {
      platform: Platform;
      ai: boolean;
      upscale?: boolean;
      photosPicker?: boolean;
      reduceMotion?: boolean;
    };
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
/** Whether AI upscale is offered: where OCR is, for the same reason. */
export const offersUpscale = window.__PICOS__?.upscale ?? false;
/** Whether the native macOS Photos Library picker (`PHPickerViewController`) is offered (macOS 13+). */
export const offersPhotosPicker = window.__PICOS__?.photosPicker ?? false;
