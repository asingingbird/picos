/**
 * Edits to `Settings.shortcuts` made in Settings ▸ Shortcuts. An override
 * is one chord or null (none); an action without one uses its defaults
 * (`lib/shortcuts.ts`). A chord belongs to one action at a time.
 */
import { ACTIONS, actionSpec, bindings, type ActionId, type ShortcutOverrides } from '../../lib/shortcuts';

export type Overrides = Record<string, string | null>;

/** What `id` is bound to: a chord, null for none, or undefined for its defaults. */
export type Binding = string | null | undefined;

function withOverride(overrides: Overrides, id: ActionId, binding: Binding): void {
  const defaults = actionSpec(id).keys;
  const isDefault =
    binding === undefined ||
    (binding === null ? defaults.length === 0 : defaults.length === 1 && defaults[0] === binding);
  if (isDefault) delete overrides[id];
  else overrides[id] = binding;
}

function chordsOf(id: ActionId, binding: Binding): readonly string[] {
  if (binding === undefined) return actionSpec(id).keys;
  return binding === null ? [] : [binding];
}

/** A chord another action has, which a new binding would take from it. */
export interface Conflict {
  action: ActionId;
  chord: string;
}

/** The chords `binding` would give `id` that other actions have, in `ACTIONS` order. */
export function takenFrom(overrides: ShortcutOverrides, id: ActionId, binding: Binding): Conflict[] {
  const chords = chordsOf(id, binding);
  const conflicts: Conflict[] = [];
  for (const action of ACTIONS) {
    if (action.id === id) continue;
    const chord = bindings(action.id, overrides).find((candidate) => chords.includes(candidate));
    if (chord !== undefined) conflicts.push({ action: action.id, chord });
  }
  return conflicts;
}

/**
 * The overrides with `id` bound to `binding`. Each action that had one of
 * its chords loses that chord and keeps one of its others, if it has any.
 */
export function assign(overrides: ShortcutOverrides, id: ActionId, binding: Binding): Overrides {
  const next: Overrides = { ...overrides };
  withOverride(next, id, binding);
  const chords = chordsOf(id, binding);
  for (const { action: other } of takenFrom(overrides, id, binding)) {
    const [kept = null] = bindings(other, overrides).filter((chord) => !chords.includes(chord));
    withOverride(next, other, kept);
  }
  return next;
}

/** Whether `id` has an override, so resetting it changes something. */
export function isCustomized(overrides: ShortcutOverrides, id: ActionId): boolean {
  return Object.hasOwn(overrides, id);
}
