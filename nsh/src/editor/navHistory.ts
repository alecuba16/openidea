/**
 * Back / Forward navigation history and the edit history behind Last Edit
 * Location, ported from the reference's `model/navHistory.ts` and
 * `model/editHistory.ts`, one pane and no inputs.
 *
 * A place is a file plus a caret position. Only a navigation records one: a
 * file switch or a jump (a declaration, a usage, a search result, Go to Line).
 * Typing and caret moves do not, as the reference's `update` skips them when
 * the target did not change. Places on the same line, or within `MERGE_LINES`
 * of the one before, collapse into it, so walking back does not repeat a place.
 *
 * The rules are pure list work, tested without a backend; `EditorArea` holds
 * the instances and feeds them.
 */
export type Place = { path: string; line: number; col: number };

/** A back entry this close to the previous one replaces it, as the reference merges. */
export const MERGE_LINES = 4;
const MAX_ENTRIES = 100;

export class NavigationHistory {
  entries: Place[] = [];
  /** Position of the current place; -1 while empty. */
  index = -1;

  current(): Place | null {
    return this.entries[this.index] ?? null;
  }

  canGoBack(): boolean {
    return this.index > 0;
  }

  canGoForward(): boolean {
    return this.index < this.entries.length - 1;
  }

  /**
   * Records where the caret is. `navigation` marks a jump (a file switch, a
   * declaration, a search result, Go to Line); a plain caret move only keeps
   * the current entry up to date, so typing never fills the history.
   */
  update(place: Place, navigation = false) {
    const cur = this.current();
    if (!cur) {
      this.entries = [place];
      this.index = 0;
      return;
    }
    const sameFile = cur.path === place.path;
    if (sameFile && (!navigation || (cur.line === place.line && cur.col === place.col))) {
      this.entries[this.index] = place;
      return;
    }
    this.entries = this.entries.slice(0, this.index + 1);
    // The place being left merges into one close before it, as the reference does.
    const prev = this.entries[this.index - 1];
    if (prev && mergeable(prev, cur)) this.entries.splice(this.index - 1, 1);
    this.entries.push(place);
    if (this.entries.length > MAX_ENTRIES) this.entries.splice(0, this.entries.length - MAX_ENTRIES);
    this.index = this.entries.length - 1;
  }

  /** The previous place, moving `index` back; null at the start. */
  back(): Place | null {
    if (!this.canGoBack()) return null;
    this.index--;
    return this.current();
  }

  /** The next place, moving `index` forward; null at the end. */
  forward(): Place | null {
    if (!this.canGoForward()) return null;
    this.index++;
    return this.current();
  }

  /** Drops the places of a deleted file and collapses newly adjacent duplicates. */
  removePath(path: string) {
    const cur = this.current();
    const kept: Place[] = [];
    let next = -1;
    for (let i = 0; i < this.entries.length; i++) {
      const entry = this.entries[i]!;
      if (entry.path === path) continue;
      const prev = kept[kept.length - 1];
      if (prev && mergeable(prev, entry)) {
        kept[kept.length - 1] = entry;
        if (entry === cur || i <= this.index) next = kept.length - 1;
      } else {
        kept.push(entry);
        if (entry === cur || (next < 0 && i >= this.index)) next = kept.length - 1;
      }
    }
    this.entries = kept;
    this.index = next;
  }

  clear() {
    this.entries = [];
    this.index = -1;
  }
}

/** Places on one file within `MERGE_LINES` of each other count as the same place. */
function mergeable(a: Place, b: Place): boolean {
  return a.path === b.path && Math.abs(a.line - b.line) <= MERGE_LINES;
}

export class EditHistory {
  entries: Place[] = [];
  /** Position of the last walk back; `entries.length` while not walking. */
  index = 0;

  /** Records an edit at `place`, merging with a close one already last. */
  record(place: Place) {
    const last = this.entries[this.entries.length - 1];
    if (last && mergeable(last, place)) {
      this.entries[this.entries.length - 1] = place;
    } else {
      this.entries = this.entries.filter((e) => !mergeable(e, place));
      this.entries.push(place);
      if (this.entries.length > MAX_ENTRIES) this.entries.splice(0, this.entries.length - MAX_ENTRIES);
    }
    this.index = this.entries.length;
  }

  /**
   * The place to go back to from `caret`: the newest edit, or the one before it
   * when the caret already is there or a walk is under way.
   */
  back(caret: Place | null): Place | null {
    let i = Math.min(this.index, this.entries.length) - 1;
    const at = (e: Place | undefined) => !!e && !!caret && e.path === caret.path && e.line === caret.line;
    if (i >= 0 && this.index === this.entries.length && at(this.entries[i])) i--;
    if (i < 0) return null;
    this.index = i;
    return this.entries[i]!;
  }

  /** The next edit towards the newest; null at the end. */
  forward(): Place | null {
    if (this.index >= this.entries.length - 1) return null;
    this.index++;
    return this.entries[this.index]!;
  }

  removePath(path: string) {
    const before = this.entries.length;
    this.entries = this.entries.filter((e) => e.path !== path);
    if (this.entries.length !== before) this.index = this.entries.length;
  }

  clear() {
    this.entries = [];
    this.index = 0;
  }
}
