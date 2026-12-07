import type { OpenedImage } from '../../lib/ipc/api';

/** A rendition that just reached the screen. */
export interface DisplayEvent {
  image: OpenedImage;
  variant: 'display' | 'full';
  url: string;
}
