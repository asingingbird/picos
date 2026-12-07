/** One entry of the command palette: an action, or a recent file to open. */
export interface PaletteItem {
  id: string;
  label: string;
  group: string;
  /** Shortcut label, e.g. `⌘O`. */
  shortcut?: string;
  /** Extra words that match, e.g. a recent file's folder. */
  keywords?: string[];
  /** Secondary text after the label, e.g. a recent file's folder. */
  detail?: string;
  disabled?: boolean;
  run: () => void;
}
