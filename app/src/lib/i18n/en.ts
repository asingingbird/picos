export const en = {
  'viewer.empty.title': 'Open an image',
  'viewer.empty.hint': 'Drop an image here, or press {shortcut}',
  'viewer.open': 'Open…',
  'viewer.openImage': 'Open Image',
  'viewer.dropToOpen': 'Drop to open',
  'viewer.previous': 'Previous Image',
  'viewer.next': 'Next Image',
  'viewer.zoomIn': 'Zoom In',
  'viewer.zoomOut': 'Zoom Out',
  'viewer.fit': 'Fit to Window',
  'viewer.fill': 'Fill Window',
  'viewer.actualSize': 'Actual Size',
  'viewer.zoomLevel': 'Zoom level {percent}%',
  'viewer.position': '{index} of {total}',
  'error.unsupportedFormat': 'picos can’t open this kind of file yet.',
  'error.io': 'The file couldn’t be read.',
  'error.decode': 'This image appears to be damaged.',
  'error.internal': 'Something went wrong.',
  'error.noImages': 'This folder has no images picos can open.',
  'window.minimize': 'Minimize',
  'window.maximize': 'Maximize',
  'window.restore': 'Restore',
  'window.close': 'Close',
  'dialog.imageFiles': 'Images',
} as const;

export type MessageKey = keyof typeof en;
export type Messages = Record<MessageKey, string>;
