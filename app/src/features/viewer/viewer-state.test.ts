import { beforeEach, describe, expect, it, vi } from 'vitest';

const { openImage, listFolder, resolveOpen } = vi.hoisted(() => ({
  openImage: vi.fn(),
  listFolder: vi.fn(),
  resolveOpen: vi.fn(),
}));

vi.mock('../../lib/ipc/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/ipc/api')>();
  return {
    ...actual,
    api: {
      ...actual.api,
      openImage,
      listFolder,
      resolveOpen,
    },
  };
});

import type { FolderEntry, FolderListing, OpenedImage } from '../../lib/ipc/api';
import { ViewerState } from './viewer-state.svelte';

function makeImage(id: number, path: string): OpenedImage {
  return {
    id,
    path,
    name: path.split('/').pop() ?? path,
    webviewNative: true,
    info: {
      format: 'png',
      width: 100,
      height: 80,
      orientation: 1,
      fileSize: 1024,
      animated: false,
      iccProfile: false,
    },
  };
}

function makeEntries(paths: string[]): FolderEntry[] {
  return paths.map((path, i) => ({
    path,
    name: path.split('/').pop() ?? path,
    thumb: i + 1,
  }));
}

describe('ViewerState', () => {
  beforeEach(() => {
    openImage.mockReset();
    listFolder.mockReset();
    resolveOpen.mockReset();
  });

  it('clears stale entries from a previous folder while listFolder is in flight, but keeps same-folder entries on reload', async () => {
    const viewer = new ViewerState();
    const folderA = ['/a/1.png', '/a/2.png'];
    openImage.mockResolvedValueOnce(makeImage(1, '/a/1.png'));
    listFolder.mockResolvedValueOnce({ entries: makeEntries(folderA), index: 0 } satisfies FolderListing);

    await viewer.openFile('/a/1.png');
    expect(viewer.entries.map((e) => e.path)).toEqual(folderA);
    expect(viewer.index).toBe(0);

    // Reloading a file in the same folder preserves entries while refreshing.
    let resolveReloadList!: (listing: FolderListing) => void;
    openImage.mockResolvedValueOnce(makeImage(2, '/a/1.png'));
    listFolder.mockImplementationOnce(
      () =>
        new Promise<FolderListing>((resolve) => {
          resolveReloadList = resolve;
        }),
    );
    const reload = viewer.openFile('/a/1.png');
    await vi.waitFor(() => expect(listFolder).toHaveBeenCalledTimes(2));
    expect(viewer.entries.map((e) => e.path)).toEqual(folderA);
    resolveReloadList({ entries: makeEntries(folderA), index: 0 });
    await reload;

    // Opening a file in a different folder immediately clears folder A's entries before listFolder resolves.
    let resolveFolderB!: (listing: FolderListing) => void;
    openImage.mockResolvedValueOnce(makeImage(3, '/b/9.png'));
    listFolder.mockImplementationOnce(
      () =>
        new Promise<FolderListing>((resolve) => {
          resolveFolderB = resolve;
        }),
    );
    const switching = viewer.openFile('/b/9.png');
    expect(viewer.entries).toEqual([]);
    expect(viewer.index).toBe(-1);

    await vi.waitFor(() => expect(listFolder).toHaveBeenCalledTimes(3));
    resolveFolderB({ entries: makeEntries(['/b/9.png']), index: 0 });
    await switching;
    expect(viewer.entries.map((e) => e.path)).toEqual(['/b/9.png']);
    expect(viewer.index).toBe(0);
  });
});
