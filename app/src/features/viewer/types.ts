import type { OpenedImage } from '../../lib/ipc/api';

/**
 * Pixels that just reached the screen: the display rendition, or full
 * resolution (the original, or every tile the current view needs).
 */
export interface DisplayEvent {
  image: OpenedImage;
  variant: 'display' | 'full';
}
