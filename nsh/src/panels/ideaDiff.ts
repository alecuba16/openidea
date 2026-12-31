/**
 * IntelliJ's text comparison, folded into one module from the reference's
 * `src/features/vcs/comparison/` (Apache-2.0, Copyright JetBrains s.r.o. and
 * contributors): lines are matched ignoring whitespace and "unimportant"
 * lines, the gaps filled and boundaries optimized, then each changed block
 * is compared by words, split into line blocks and squashed back
 * (ComparisonManagerImpl.compareLinesInner and processBlocks, ByLineRt,
 * ByWordRt, ByCharRt, ChunkOptimizer, DiffIterable, MyersLCS, PatienceIntLCS,
 * UniqueLCS, Reindexer, TrimUtil). The reference's diff viewer builds its
 * chunks from exactly these rules (`src/features/vcs/diffOptions.ts`'s
 * `ideaDiffConfig`, defaults `ignore: "none", highlight: "words"`); this
 * port's Compare window draws the same alignment over the two texts it
 * already reads, so the rows match the reference's side-by-side diff.
 *
 * `ideaDiffRows` turns the line fragments into the `DiffRow`s the Compare
 * window draws: an unchanged run pairs both sides row for row, a fragment
 * wider on one side leaves the shorter side blank, and the inner word ranges
 * mark the changed words inside a modified row pair.
 */

export interface Range {
  readonly start1: number;
  readonly end1: number;
  readonly start2: number;
  readonly end2: number;
}

export const range = (start1: number, end1: number, start2: number, end2: number): Range => ({
  start1,
  end1,
  start2,
  end2,
});

export const isEmptyRange = (r: Range) => r.start1 === r.end1 && r.start2 === r.end2;

/** The sequences differ too much to be compared (DiffTooBigException). */
export class DiffTooBigError extends Error {
  constructor() {
    super("Diff is too big");
  }
}

/** Thrown inside the LCS when a bounded search gives up (FilesTooBigForDiffException). */
class FilesTooBig extends Error {}

/** Changed ranges between two int sequences (Diff.buildChanges). */
export function diffInts(a: ArrayLike<number>, b: ArrayLike<number>): Range[] {
  const n1 = a.length;
  const n2 = b.length;
  let startShift = 0;
  while (startShift < Math.min(n1, n2) && a[startShift] === b[startShift]) startShift++;
  let endCut = 0;
  while (endCut < Math.min(n1, n2) - startShift && a[n1 - endCut - 1] === b[n2 - endCut - 1]) endCut++;
  const len1 = n1 - startShift - endCut;
  const len2 = n2 - startShift - endCut;
  if (len1 === 0 || len2 === 0)
    return len1 || len2 ? [range(startShift, startShift + len1, startShift, startShift + len2)] : [];
  const ints1 = Int32Array.from({ length: len1 }, (_, i) => a[startShift + i]!);
  const ints2 = Int32Array.from({ length: len2 }, (_, i) => b[startShift + i]!);
  try {
    return buildChanges(ints1, ints2, startShift);
  } catch (e) {
    if (e instanceof FilesTooBig) throw new DiffTooBigError();
    throw e;
  }
}

/** Changed ranges between two sequences of keys, equal keys being equal elements. */
export function diffKeys<T>(a: readonly T[], b: readonly T[]): Range[] {
  const numbers = new Map<T, number>();
  const enumerate = (xs: readonly T[]) =>
    Int32Array.from(xs, (x) => {
      let n = numbers.get(x);
      if (n === undefined) numbers.set(x, (n = numbers.size + 1));
      return n;
    });
  return diffInts(enumerate(a), enumerate(b));
}

function buildChanges(ints1: Int32Array, ints2: Int32Array, startShift: number): Range[] {
  const out: Range[] = [];
  let index1 = startShift;
  let index2 = startShift;
  const builder: LCSBuilder = {
    addEqual(length) {
      index1 += length;
      index2 += length;
    },
    addChange(first, second) {
      out.push(range(index1, index1 + first, index2, index2 + second));
      index1 += first;
      index2 += second;
    },
  };
  const reindexer = new Reindexer();
  const [discarded1, discarded2] = reindexer.discardUnique(ints1, ints2);
  if (discarded1.length === 0 && discarded2.length === 0) {
    builder.addChange(ints1.length, ints2.length);
    return out;
  }
  let changes: [Uint8Array, Uint8Array];
  try {
    const lcs = new MyersLCS(discarded1, discarded2);
    lcs.executeWithThreshold();
    changes = lcs.changes;
  } catch (e) {
    if (!(e instanceof FilesTooBig)) throw e;
    const lcs = new PatienceLCS(discarded1, discarded2);
    lcs.execute(true);
    changes = lcs.changes;
  }
  reindexer.reindex(changes, builder);
  return out;
}

interface LCSBuilder {
  addEqual(length: number): void;
  addChange(first: number, second: number): void;
}

const fill = (bits: Uint8Array, from: number, to: number, value = 1) => {
  if (to > from) bits.fill(value, from, to);
};

/** Myers' O(ND) diff with linear space (MyersLCS); `changes` marks the unmatched elements. */
class MyersLCS {
  private readonly vForward: Int32Array;
  private readonly vBackward: Int32Array;

  constructor(
    private readonly first: Int32Array,
    private readonly second: Int32Array,
    private readonly start1 = 0,
    private readonly count1 = first.length,
    private readonly start2 = 0,
    private readonly count2 = second.length,
    private readonly changes1: Uint8Array = new Uint8Array(first.length),
    private readonly changes2: Uint8Array = new Uint8Array(second.length),
  ) {
    fill(changes1, start1, start1 + count1);
    fill(changes2, start2, start2 + count2);
    this.vForward = new Int32Array(count1 + count2 + 1);
    this.vBackward = new Int32Array(count1 + count2 + 1);
  }

  get changes(): [Uint8Array, Uint8Array] {
    return [this.changes1, this.changes2];
  }

  /** Bounds D by A + B·√N: expected O(N) under common assumptions. */
  executeLinear() {
    this.run(20000 + 10 * Math.floor(Math.sqrt(this.count1 + this.count2)), false);
  }

  executeWithThreshold() {
    this.run(Math.max(20000 + 10 * Math.floor(Math.sqrt(this.count1 + this.count2)), DELTA_THRESHOLD_SIZE), true);
  }

  private run(threshold: number, throwException: boolean) {
    if (this.count1 === 0 || this.count2 === 0) return;
    this.execute(0, this.count1, 0, this.count2, Math.min(threshold, this.count1 + this.count2), throwException);
  }

  // LCS(old[oldStart, oldEnd), new[newStart, newEnd))
  private execute(
    oldStart: number,
    oldEnd: number,
    newStart: number,
    newEnd: number,
    differenceEstimate: number,
    throwException: boolean,
  ) {
    if (!(oldStart < oldEnd && newStart < newEnd)) return;
    const { vForward: VF, vBackward: VB } = this;
    const oldLength = oldEnd - oldStart;
    const newLength = newEnd - newStart;
    VF[newLength + 1] = 0;
    VB[newLength + 1] = 0;
    const halfD = (differenceEstimate + 1) >> 1;
    let xx = -1;
    let kk = -1;
    let td = -1;

    loop: for (let d = 0; d <= halfD; d++) {
      const L = newLength + Math.max(-d, -newLength + ((d ^ newLength) & 1));
      const R = newLength + Math.min(d, oldLength - ((d ^ oldLength) & 1));
      for (let k = L; k <= R; k += 2) {
        const x = k === L || (k !== R && VF[k - 1]! < VF[k + 1]!) ? VF[k + 1]! : VF[k - 1]! + 1;
        const y = x - k + newLength;
        const forward =
          x + this.commonForward(oldStart + x, newStart + y, Math.min(oldEnd - oldStart - x, newEnd - newStart - y));
        VF[k] = forward;
      }

      if ((oldLength - newLength) % 2 !== 0) {
        for (let k = L; k <= R; k += 2) {
          if (oldLength - (d - 1) <= k && k <= oldLength + (d - 1)) {
            if (VF[k]! + VB[newLength + oldLength - k]! >= oldLength) {
              xx = VF[k]!;
              kk = k;
              td = 2 * d - 1;
              break loop;
            }
          }
        }
      }

      for (let k = L; k <= R; k += 2) {
        const x = k === L || (k !== R && VB[k - 1]! < VB[k + 1]!) ? VB[k + 1]! : VB[k - 1]! + 1;
        const y = x - k + newLength;
        const backward =
          x +
          this.commonBackward(oldEnd - 1 - x, newEnd - 1 - y, Math.min(oldEnd - oldStart - x, newEnd - newStart - y));
        VB[k] = backward;
      }

      if ((oldLength - newLength) % 2 === 0) {
        for (let k = L; k <= R; k += 2) {
          if (oldLength - d <= k && k <= oldLength + d) {
            if (VF[oldLength + newLength - k]! + VB[k]! >= oldLength) {
              xx = oldLength - VB[k]!;
              kk = oldLength + newLength - k;
              td = 2 * d;
              break loop;
            }
          }
        }
      }
    }

    if (td > 1) {
      const yy = xx - kk + newLength;
      const oldDiff = (td + 1) >> 1;
      if (0 < xx && 0 < yy) this.execute(oldStart, oldStart + xx, newStart, newStart + yy, oldDiff, throwException);
      if (oldStart + xx < oldEnd && newStart + yy < newEnd)
        this.execute(oldStart + xx, oldEnd, newStart + yy, newEnd, td - oldDiff, throwException);
    } else if (td >= 0) {
      let x = oldStart;
      let y = newStart;
      while (x < oldEnd && y < newEnd) {
        const common = this.commonForward(x, y, Math.min(oldEnd - x, newEnd - y));
        if (common > 0) {
          fill(this.changes1, this.start1 + x, this.start1 + x + common, 0);
          fill(this.changes2, this.start2 + y, this.start2 + y + common, 0);
          x += common;
          y += common;
        } else if (oldEnd - oldStart > newEnd - newStart) x++;
        else y++;
      }
    } else if (throwException) {
      throw new FilesTooBig();
    }
  }

  private commonForward(oldIndex: number, newIndex: number, maxLength: number): number {
    let x = oldIndex;
    let y = newIndex;
    maxLength = Math.min(maxLength, this.count1 - oldIndex, this.count2 - newIndex);
    while (x - oldIndex < maxLength && this.first[this.start1 + x] === this.second[this.start2 + y]) {
      x++;
      y++;
    }
    return x - oldIndex;
  }

  private commonBackward(oldIndex: number, newIndex: number, maxLength: number): number {
    let x = oldIndex;
    let y = newIndex;
    maxLength = Math.min(maxLength, Math.min(oldIndex, newIndex) + 1);
    while (oldIndex - x < maxLength && this.first[this.start1 + x] === this.second[this.start2 + y]) {
      x--;
      y--;
    }
    return oldIndex - x;
  }
}

const DELTA_THRESHOLD_SIZE = 20000;

/** Patience diff (PatienceIntLCS): unique common elements anchor the match, Myers fills the gaps. */
class PatienceLCS {
  private readonly changes1: Uint8Array;
  private readonly changes2: Uint8Array;

  constructor(
    private readonly first: Int32Array,
    private readonly second: Int32Array,
  ) {
    this.changes1 = new Uint8Array(first.length);
    this.changes2 = new Uint8Array(second.length);
  }

  get changes(): [Uint8Array, Uint8Array] {
    return [this.changes1, this.changes2];
  }

  execute(failOnSmallReduction = false) {
    this.run(0, this.first.length, 0, this.second.length, failOnSmallReduction ? 2 : -1);
  }

  private run(start1: number, count1: number, start2: number, count2: number, thresholdCheckCounter: number) {
    if (count1 === 0 && count2 === 0) return;
    if (count1 === 0 || count2 === 0) return this.addChange(start1, count1, start2, count2);

    let startOffset = 0;
    while (
      startOffset < Math.min(count1, count2) &&
      this.first[start1 + startOffset] === this.second[start2 + startOffset]
    )
      startOffset++;
    start1 += startOffset;
    start2 += startOffset;
    count1 -= startOffset;
    count2 -= startOffset;
    let endOffset = 0;
    while (
      endOffset < Math.min(count1, count2) &&
      this.first[start1 + count1 - endOffset - 1] === this.second[start2 + count2 - endOffset - 1]
    )
      endOffset++;
    count1 -= endOffset;
    count2 -= endOffset;

    if (count1 === 0 || count2 === 0) return this.addChange(start1, count1, start2, count2);

    if (thresholdCheckCounter === 0) this.checkReduction(count1, count2);
    thresholdCheckCounter = Math.max(-1, thresholdCheckCounter - 1);

    const matching = uniqueLCS(this.first, this.second, start1, count1, start2, count2);
    if (!matching) {
      if (thresholdCheckCounter >= 0) this.checkReduction(count1, count2);
      new MyersLCS(
        this.first,
        this.second,
        start1,
        count1,
        start2,
        count2,
        this.changes1,
        this.changes2,
      ).executeLinear();
      return;
    }
    const [m1, m2] = matching;
    const matched = m1.length;
    this.run(start1, m1[0]!, start2, m2[0]!, thresholdCheckCounter);
    for (let i = 1; i < matched; i++) {
      const s1 = m1[i - 1]! + 1;
      const s2 = m2[i - 1]! + 1;
      const c1 = m1[i]! - s1;
      const c2 = m2[i]! - s2;
      if (c1 > 0 || c2 > 0) this.run(start1 + s1, c1, start2 + s2, c2, thresholdCheckCounter);
    }
    let s1: number, c1: number, s2: number, c2: number;
    if (m1[matched - 1] === count1 - 1) [s1, c1] = [count1 - 1, 0];
    else [s1, c1] = [m1[matched - 1]! + 1, count1 - m1[matched - 1]! - 1];
    if (m2[matched - 1] === count2 - 1) [s2, c2] = [count2 - 1, 0];
    else [s2, c2] = [m2[matched - 1]! + 1, count2 - m2[matched - 1]! - 1];
    this.run(start1 + s1, c1, start2 + s2, c2, thresholdCheckCounter);
  }

  private addChange(start1: number, count1: number, start2: number, count2: number) {
    fill(this.changes1, start1, start1 + count1);
    fill(this.changes2, start2, start2 + count2);
  }

  private checkReduction(count1: number, count2: number) {
    if (count1 * 2 < this.first.length) return;
    if (count2 * 2 < this.second.length) return;
    throw new FilesTooBig();
  }
}

/** Longest increasing run of the elements unique on both sides (UniqueLCS), as relative indexes; null if none. */
function uniqueLCS(
  first: Int32Array,
  second: Int32Array,
  start1: number,
  count1: number,
  start2: number,
  count2: number,
): [Int32Array, Int32Array] | null {
  // key -> (offset1 + 1), or -1 when repeated; match: offset1 -> (offset2 + 1)
  const map = new Map<number, number>();
  const match = new Int32Array(count1);
  for (let i = 0; i < count1; i++) {
    const key = first[start1 + i]!;
    const value = map.get(key) ?? 0;
    if (value === -1) continue;
    map.set(key, value === 0 ? i + 1 : -1);
  }
  let count = 0;
  for (let i = 0; i < count2; i++) {
    const key = second[start2 + i]!;
    const value = map.get(key) ?? 0;
    if (value === 0 || value === -1) continue;
    if (match[value - 1] === 0) {
      match[value - 1] = i + 1;
      count++;
    } else {
      match[value - 1] = 0;
      map.set(key, -1);
      count--;
    }
  }
  if (count === 0) return null;

  const sequence = new Int32Array(count);
  const lastElement = new Int32Array(count);
  const predecessor = new Int32Array(count1);
  let length = 0;
  for (let i = 0; i < count1; i++) {
    const m = match[i]!;
    if (m === 0) continue;
    // first j with sequence[j] > m (elements are distinct)
    let lo = 0;
    let hi = length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (sequence[mid]! < m) lo = mid + 1;
      else hi = mid;
    }
    sequence[lo] = m;
    lastElement[lo] = i;
    predecessor[i] = lo > 0 ? lastElement[lo - 1]! : -1;
    if (lo === length) length++;
  }
  const ret: [Int32Array, Int32Array] = [new Int32Array(length), new Int32Array(length)];
  for (let i = length - 1, curr = lastElement[length - 1]!; curr !== -1; i--, curr = predecessor[curr]!) {
    ret[0][i] = curr;
    ret[1][i] = match[curr]! - 1;
  }
  return ret;
}

/** Drops elements that can't be matched and maps the result back (Reindexer). */
class Reindexer {
  private readonly oldIndices: [Int32Array, Int32Array] = [new Int32Array(0), new Int32Array(0)];
  private readonly originalLengths = [-1, -1];
  private readonly discardedLengths = [-1, -1];

  discardUnique(ints1: Int32Array, ints2: Int32Array): [Int32Array, Int32Array] {
    const discarded1 = this.discard(ints2, ints1, 0);
    return [discarded1, this.discard(discarded1, ints2, 1)];
  }

  private discard(needed: Int32Array, toDiscard: Int32Array, arrayIndex: 0 | 1): Int32Array {
    this.originalLengths[arrayIndex] = toDiscard.length;
    const present = new Set(needed);
    const discarded: number[] = [];
    const oldIndices: number[] = [];
    for (let i = 0; i < toDiscard.length; i++) {
      if (present.has(toDiscard[i]!)) {
        discarded.push(toDiscard[i]!);
        oldIndices.push(i);
      }
    }
    this.oldIndices[arrayIndex] = Int32Array.from(oldIndices);
    this.discardedLengths[arrayIndex] = discarded.length;
    return Int32Array.from(discarded);
  }

  reindex(discardedChanges: [Uint8Array, Uint8Array], builder: LCSBuilder) {
    const [orig1, orig2] = this.originalLengths as [number, number];
    const [disc1, disc2] = this.discardedLengths as [number, number];
    const [old1, old2] = this.oldIndices;
    let changes1: Uint8Array;
    let changes2: Uint8Array;
    if (disc1 === orig1 && disc2 === orig2) {
      [changes1, changes2] = discardedChanges;
    } else {
      changes1 = new Uint8Array(orig1);
      changes2 = new Uint8Array(orig2);
      const increment = (indexes: Int32Array, i: number, set: Uint8Array, length: number) => {
        fill(set, indexes[i]! + 1, i + 1 < indexes.length ? indexes[i + 1]! : length);
        return i + 1;
      };
      let x = 0;
      let y = 0;
      while (x < disc1 || y < disc2) {
        if (x < disc1 && y < disc2 && !discardedChanges[0][x] && !discardedChanges[1][y]) {
          x = increment(old1, x, changes1, orig1);
          y = increment(old2, y, changes2, orig2);
        } else if (discardedChanges[0][x]) {
          changes1[old1[x]!] = 1;
          x = increment(old1, x, changes1, orig1);
        } else if (discardedChanges[1][y]) {
          changes2[old2[y]!] = 1;
          y = increment(old2, y, changes2, orig2);
        }
      }
      fill(changes1, 0, disc1 === 0 ? orig1 : old1[0]!);
      fill(changes2, 0, disc2 === 0 ? orig2 : old2[0]!);
    }

    let x = 0;
    let y = 0;
    while (x < orig1 && y < orig2) {
      const startX = x;
      while (x < orig1 && y < orig2 && !changes1[x] && !changes2[y]) {
        x++;
        y++;
      }
      if (x > startX) builder.addEqual(x - startX);
      let dx = 0;
      let dy = 0;
      while (x < orig1 && changes1[x]) {
        dx++;
        x++;
      }
      while (y < orig2 && changes2[y]) {
        dy++;
        y++;
      }
      if (dx !== 0 || dy !== 0) builder.addChange(dx, dy);
    }
    if (x !== orig1 || y !== orig2) builder.addChange(orig1 - x, orig2 - y);
  }
}

// --- DiffIterable (IntelliJ's DiffIterable and DiffIterableUtil, ported) ---

export interface DiffIterable {
  readonly length1: number;
  readonly length2: number;
  readonly changes: readonly Range[];
}

export const create = (changes: readonly Range[], length1: number, length2: number): DiffIterable => ({
  length1,
  length2,
  changes,
});

/** The ranges between the changes (ChangeDiffIterableBase.UnchangedIterator). */
export function unchanged(it: DiffIterable): Range[] {
  const out: Range[] = [];
  let last1 = 0;
  let last2 = 0;
  let i = 0;
  const { changes } = it;
  if (changes.length && changes[0]!.start1 === 0 && changes[0]!.start2 === 0) {
    last1 = changes[0]!.end1;
    last2 = changes[0]!.end2;
    i = 1;
  }
  for (; i < changes.length; i++) {
    const c = changes[i]!;
    out.push(range(last1, c.start1, last2, c.start2));
    last1 = c.end1;
    last2 = c.end2;
  }
  if (last1 !== it.length1 || last2 !== it.length2) out.push(range(last1, it.length1, last2, it.length2));
  return out;
}

export const invert = (it: DiffIterable): DiffIterable => create(unchanged(it), it.length1, it.length2);

export const createUnchanged = (ranges: readonly Range[], length1: number, length2: number) =>
  invert(create(ranges, length1, length2));

/** Changes of sequences of keys compared by equality (DiffIterableUtil.diff). */
export const diffSequences = <T>(a: readonly T[], b: readonly T[]): DiffIterable =>
  create(diffKeys(a, b), a.length, b.length);

/** The part of `changed` inside the given ranges, relative to their starts (SubiterableDiffIterable). */
export function subIterable(
  changed: readonly Range[],
  start1: number,
  end1: number,
  start2: number,
  end2: number,
  firstIndex: number,
): DiffIterable {
  const out: Range[] = [];
  for (let i = firstIndex; i < changed.length; i++) {
    const r = changed[i]!;
    if (r.end1 < start1 || r.end2 < start2) continue;
    if (r.start1 > end1 || r.start2 > end2) break;
    const sub = range(
      Math.max(start1, r.start1) - start1,
      Math.min(end1, r.end1) - start1,
      Math.max(start2, r.start2) - start2,
      Math.min(end2, r.end2) - start2,
    );
    if (!isEmptyRange(sub)) out.push(sub);
  }
  return create(out, end1 - start1, end2 - start2);
}

/** Collects changes from the equal ranges marked in order (DiffIterableUtil.ChangeBuilder). */
export class ChangeBuilder {
  index1 = 0;
  index2 = 0;
  protected readonly changes: Range[] = [];

  constructor(
    readonly length1: number,
    readonly length2: number,
  ) {}

  markEqual(index1: number, index2: number, end1 = index1 + 1, end2 = index2 + 1) {
    if (index1 === end1 && index2 === end2) return;
    if (this.index1 !== index1 || this.index2 !== index2) this.addChange(this.index1, this.index2, index1, index2);
    this.index1 = end1;
    this.index2 = end2;
  }

  markEqualCount(index1: number, index2: number, count: number) {
    this.markEqual(index1, index2, index1 + count, index2 + count);
  }

  finish(): DiffIterable {
    if (this.length1 !== this.index1 || this.length2 !== this.index2) {
      this.addChange(this.index1, this.index2, this.length1, this.length2);
      this.index1 = this.length1;
      this.index2 = this.length2;
    }
    return create(this.changes, this.length1, this.length2);
  }

  protected addChange(start1: number, start2: number, end1: number, end2: number) {
    this.changes.push(range(start1, end1, start2, end2));
  }
}

/** A ChangeBuilder that shrinks each change by its equal ends (ExpandChangeBuilder). */
export class ExpandChangeBuilder<T> extends ChangeBuilder {
  constructor(
    private readonly objects1: readonly T[],
    private readonly objects2: readonly T[],
  ) {
    super(objects1.length, objects2.length);
  }

  protected override addChange(start1: number, start2: number, end1: number, end2: number) {
    const r = expandEqual(this.objects1, this.objects2, start1, start2, end1, end2);
    if (!isEmptyRange(r)) super.addChange(r.start1, r.start2, r.end1, r.end2);
  }
}

/** Shrinks `[start, end)` by the equal elements at both ends (TrimUtil.expand). */
export function expandEqual<T>(
  a: ArrayLike<T>,
  b: ArrayLike<T>,
  start1: number,
  start2: number,
  end1: number,
  end2: number,
): Range {
  const forward = expandForward(a, b, start1, start2, end1, end2);
  start1 += forward;
  start2 += forward;
  const backward = expandBackward(a, b, start1, start2, end1, end2);
  return range(start1, end1 - backward, start2, end2 - backward);
}

export function expandForward<T>(
  a: ArrayLike<T>,
  b: ArrayLike<T>,
  start1: number,
  start2: number,
  end1: number,
  end2: number,
): number {
  const old = start1;
  while (start1 < end1 && start2 < end2 && a[start1] === b[start2]) {
    start1++;
    start2++;
  }
  return start1 - old;
}

export function expandBackward<T>(
  a: ArrayLike<T>,
  b: ArrayLike<T>,
  start1: number,
  start2: number,
  end1: number,
  end2: number,
): number {
  const old = end1;
  while (start1 < end1 && start2 < end2 && a[end1 - 1] === b[end2 - 1]) {
    end1--;
    end2--;
  }
  return old - end1;
}

// --- Text policies (IntelliJ's TrimUtil, ComparisonUtil, CharacterUtils, ported) ---

export type ComparisonPolicy = "default" | "trim" | "ignore";

/** Whitespace for comparison purposes: space, tab and line break only (Strings.isWhiteSpace). */
export const isSpace = (c: string | undefined) => c === " " || c === "\t" || c === "\n";

const isSpaceCode = (c: number) => c === 32 || c === 9 || c === 10;

/** ASCII punctuation, except `_`. */
export function isPunctuation(c: number): boolean {
  if (c === 95) return false;
  return (c >= 33 && c <= 47) || (c >= 58 && c <= 64) || (c >= 91 && c <= 96) || (c >= 123 && c <= 126);
}

export const isWhiteSpaceCodePoint = (c: number) => c < 128 && isSpaceCode(c);

export const isAlpha = (c: number) => !isWhiteSpaceCodePoint(c) && !isPunctuation(c);

const DECIMAL_DIGIT = /\p{Nd}/u;
const IDEOGRAPHIC = /\p{Ideographic}/u;
const ALPHABETIC = /\p{Alphabetic}/u;
const SPACELESS_SCRIPT = /[\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Javanese}]/u;

/** Characters that are words on their own: CJK, Thai, symbols, anything outside the BMP. */
export function isContinuousScript(c: number): boolean {
  if (c < 128) return false;
  const s = String.fromCodePoint(c);
  if (DECIMAL_DIGIT.test(s)) return false;
  if (c > 0xffff) return true;
  if (IDEOGRAPHIC.test(s)) return true;
  if (!ALPHABETIC.test(s)) return true;
  return SPACELESS_SCRIPT.test(s);
}

export const charCount = (codePoint: number) => (codePoint >= 0x10000 ? 2 : 1);

export function trimStart(text: string, start: number, end: number): number {
  while (start < end && isSpace(text[start])) start++;
  return start;
}

export function trimEnd(text: string, start: number, end: number): number {
  while (start < end && isSpace(text[end - 1])) end--;
  return end;
}

/** Both sides of a range without their surrounding whitespace. */
export function trimRange(text1: string, text2: string, r: Range): Range {
  const start1 = trimStart(text1, r.start1, r.end1);
  const start2 = trimStart(text2, r.start2, r.end2);
  return range(start1, trimEnd(text1, start1, r.end1), start2, trimEnd(text2, start2, r.end2));
}

/** Shrinks a range by the equal whitespace at both ends (TrimUtil.expandWhitespaces). */
export function expandWhitespaces(text1: string, text2: string, r: Range): Range {
  const forward = expandWhitespacesForward(text1, text2, r.start1, r.start2, r.end1, r.end2);
  const start1 = r.start1 + forward;
  const start2 = r.start2 + forward;
  const backward = expandWhitespacesBackward(text1, text2, start1, start2, r.end1, r.end2);
  return range(start1, r.end1 - backward, start2, r.end2 - backward);
}

export function expandWhitespacesForward(
  text1: string,
  text2: string,
  start1: number,
  start2: number,
  end1: number,
  end2: number,
): number {
  const old = start1;
  while (start1 < end1 && start2 < end2 && text1[start1] === text2[start2] && isSpace(text1[start1])) {
    start1++;
    start2++;
  }
  return start1 - old;
}

export function expandWhitespacesBackward(
  text1: string,
  text2: string,
  start1: number,
  start2: number,
  end1: number,
  end2: number,
): number {
  const old = end1;
  while (start1 < end1 && start2 < end2 && text1[end1 - 1] === text2[end2 - 1] && isSpace(text1[end1 - 1])) {
    end1--;
    end2--;
  }
  return old - end1;
}

/** The text without whitespace (StringsKmp.equalsIgnoreWhitespaces compares these). */
export const stripSpaces = (s: string) => s.replace(/[ \t\n]+/g, "");

/** The text without surrounding whitespace. */
export function trimSpaces(s: string): string {
  const start = trimStart(s, 0, s.length);
  return s.slice(start, trimEnd(s, start, s.length));
}

/** A line's identity under a policy: equal keys are equal lines (ComparisonUtil.isEquals). */
export function lineKey(s: string, policy: ComparisonPolicy): string {
  return policy === "default" ? s : policy === "trim" ? trimSpaces(s) : stripSpaces(s);
}

/** Texts equal under a policy, trimming every line for "trim" (ComparisonUtil.isEqualTexts). */
export function isEqualTexts(text1: string, text2: string, policy: ComparisonPolicy): boolean {
  if (policy === "default") return text1 === text2;
  if (policy === "ignore") return stripSpaces(text1) === stripSpaces(text2);
  const lines1 = text1.split("\n");
  const lines2 = text2.split("\n");
  return lines1.length === lines2.length && lines1.every((l, i) => trimSpaces(l) === trimSpaces(lines2[i]!));
}

export const isEqualsRange = (text1: string, text2: string, r: Range) =>
  text1.slice(r.start1, r.end1) === text2.slice(r.start2, r.end2);

export const isEqualsIgnoreWhitespacesRange = (text1: string, text2: string, r: Range) =>
  stripSpaces(text1.slice(r.start1, r.end1)) === stripSpaces(text2.slice(r.start2, r.end2));

// --- Character comparison (IntelliJ's ByCharRt.comparePunctuation, ported) ---

/** Character-level comparison of punctuation: only punctuation is matched, everything else stays changed. */
export function comparePunctuation(text1: string, text2: string): DiffIterable {
  const chars = (text: string) => {
    const codes: number[] = [];
    const offsets: number[] = [];
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      if (isPunctuation(c)) {
        codes.push(c);
        offsets.push(i);
      }
    }
    return { codes, offsets };
  };
  const chars1 = chars(text1);
  const chars2 = chars(text2);
  const changes = diffSequences(chars1.codes, chars2.codes);
  const builder = new ChangeBuilder(text1.length, text2.length);
  for (const r of unchanged(changes))
    for (let i = 0; i < r.end1 - r.start1; i++)
      builder.markEqual(chars1.offsets[r.start1 + i]!, chars2.offsets[r.start2 + i]!);
  return builder.finish();
}

/** Matches non-whitespace Unicode code points, with offsets in the original UTF-16 text. */
export function compareNonWhitespaceCharacters(text1: string, text2: string): DiffIterable {
  const chars = (text: string) => {
    const codes: number[] = [];
    const offsets: number[] = [];
    for (let i = 0; i < text.length;) {
      const code = text.codePointAt(i)!;
      if (!isWhiteSpaceCodePoint(code)) {
        codes.push(code);
        offsets.push(i);
      }
      i += code > 0xffff ? 2 : 1;
    }
    return { codes, offsets };
  };
  const a = chars(text1);
  const b = chars(text2);
  const builder = new ChangeBuilder(text1.length, text2.length);
  for (const r of unchanged(diffSequences(a.codes, b.codes))) {
    for (let i = 0; i < r.end1 - r.start1; i++) {
      const fromA = a.offsets[r.start1 + i]!;
      const fromB = b.offsets[r.start2 + i]!;
      const length = a.codes[r.start1 + i]! > 0xffff ? 2 : 1;
      builder.markEqualCount(fromA, fromB, length);
    }
  }
  return builder.finish();
}

// --- ChunkOptimizer (IntelliJ's ChunkOptimizer, ported) ---

/** `touchLeft`: the changes touch on the left side; returns the shift (> 0 forward, < 0 backward). */
type GetShift = (
  touchLeft: boolean,
  equalForward: number,
  equalBackward: number,
  range1: Range,
  range2: Range,
) => number;

function optimize<T>(data1: readonly T[], data2: readonly T[], iterable: DiffIterable, getShift: GetShift) {
  const ranges: Range[] = [];
  const processLastRanges = (): void => {
    if (ranges.length < 2) return;
    const range1 = ranges[ranges.length - 2]!;
    const range2 = ranges[ranges.length - 1]!;
    // Changes that don't touch can't be optimized (the input would not be an LCS).
    if (range1.end1 !== range2.start1 && range1.end2 !== range2.start2) return;
    const count1 = range1.end1 - range1.start1;
    const count2 = range2.end1 - range2.start1;
    const equalForward = expandForward(
      data1,
      data2,
      range1.end1,
      range1.end2,
      Math.min(range1.end1 + count2, data1.length),
      Math.min(range1.end2 + count2, data2.length),
    );
    const equalBackward = expandBackward(
      data1,
      data2,
      Math.max(range2.start1 - count1, 0),
      Math.max(range2.start2 - count1, 0),
      range2.start1,
      range2.start2,
    );
    if (equalForward === 0 && equalBackward === 0) return;
    // merge chunks left [A]B[B] -> [AB]B
    if (equalForward === count2) {
      ranges.splice(-2, 2, range(range1.start1, range1.end1 + count2, range1.start2, range1.end2 + count2));
      return processLastRanges();
    }
    // merge chunks right [A]A[B] -> A[AB]
    if (equalBackward === count1) {
      ranges.splice(-2, 2, range(range2.start1 - count1, range2.end1, range2.start2 - count1, range2.end2));
      return processLastRanges();
    }
    const shift = getShift(range1.end1 === range2.start1, equalForward, equalBackward, range1, range2);
    if (shift !== 0)
      ranges.splice(
        -2,
        2,
        range(range1.start1, range1.end1 + shift, range1.start2, range1.end2 + shift),
        range(range2.start1 + shift, range2.end1, range2.start2 + shift, range2.end2),
      );
  };
  for (const r of unchanged(iterable)) {
    ranges.push(r);
    processLastRanges();
  }
  return createUnchanged(ranges, data1.length, data2.length);
}

export interface WordChunk {
  readonly offset1: number;
  readonly offset2: number;
  readonly newline: boolean;
}

/**
 * Words: fewer chunks, and fewer changed "sentences" (runs of words not
 * separated by whitespace): "[AX] [AZ]" - "[AX] AY [AZ]", not "[AX A][Z]".
 */
export function optimizeWordChunks(
  keys1: readonly string[],
  keys2: readonly string[],
  words1: readonly WordChunk[],
  words2: readonly WordChunk[],
  text1: string,
  text2: string,
  iterable: DiffIterable,
): DiffIterable {
  const separated = (text: string, word1: WordChunk, word2: WordChunk) => {
    if (word1.newline || word2.newline) return true;
    for (let i = word1.offset2; i < word2.offset1; i++) if (isSpace(text[i])) return true;
    return false;
  };
  const edgeShift = (text: string, words: readonly WordChunk[], offset: number, count: number, ltr: boolean) => {
    for (let i = 0; i < count; i++) {
      const [w1, w2] = ltr
        ? [words[offset + i]!, words[offset + i + 1]!]
        : [words[offset - i - 1]!, words[offset - i]!];
      if (separated(text, w1, w2)) return i + 1;
    }
    return -1;
  };
  return optimize(keys1, keys2, iterable, (touchLeft, equalForward, equalBackward, _range1, range2) => {
    const words = touchLeft ? words1 : words2;
    const text = touchLeft ? text1 : text2;
    const touchStart = touchLeft ? range2.start1 : range2.start2;
    // already separated by whitespace
    if (separated(text, words[touchStart - 1]!, words[touchStart]!)) return 0;
    // shift chunks left [X]A Y[A ZA] -> [XA] YA [ZA]
    const left = edgeShift(text, words, touchStart, equalForward, true);
    if (left > 0) return left;
    // shift chunks right [AX A]Y A[Z] -> [AX] AY [AZ]
    const right = edgeShift(text, words, touchStart - 1, equalBackward, false);
    if (right > 0) return -right;
    return 0;
  });
}

/** Lines with at most this many non-space characters are "unimportant" (`}`, blank). */
export const UNIMPORTANT_LINE_CHAR_COUNT = 3;

export interface LineInfo {
  readonly key: string;
  readonly nonSpaceChars: number;
}

/**
 * Lines: fewer chunks, and insertions / deletions bounded by an empty (or
 * unimportant) line: "ABooYZ [ABuuYZ ]ABzzYZ", not "ABooYZ AB[uuYZ AB]zzYZ".
 */
export function optimizeLineChunks(
  lines1: readonly LineInfo[],
  lines2: readonly LineInfo[],
  iterable: DiffIterable,
): DiffIterable {
  const nextUnimportant = (lines: readonly LineInfo[], offset: number, count: number, threshold: number) => {
    for (let i = 0; i < count; i++) if (lines[offset + i]!.nonSpaceChars <= threshold) return i;
    return -1;
  };
  const prevUnimportant = (lines: readonly LineInfo[], offset: number, count: number, threshold: number) => {
    for (let i = 0; i < count; i++) if (lines[offset - i]!.nonSpaceChars <= threshold) return i;
    return -1;
  };
  const toShift = (forward: number, backward: number): number | null => {
    if (forward === -1 && backward === -1) return null;
    if (forward === 0 || backward === 0) return 0;
    return forward !== -1 ? forward : -backward;
  };
  const keys1 = lines1.map((l) => l.key);
  const keys2 = lines2.map((l) => l.key);
  return optimize(keys1, keys2, iterable, (touchLeft, equalForward, equalBackward, range1, range2) => {
    // an empty line boundary in unchanged lines: the insertion / deletion goes right before / after it
    const unchangedBoundary = (threshold: number) => {
      const lines = touchLeft ? lines1 : lines2;
      const touchStart = touchLeft ? range2.start1 : range2.start2;
      return toShift(
        nextUnimportant(lines, touchStart, equalForward + 1, threshold),
        prevUnimportant(lines, touchStart - 1, equalBackward + 1, threshold),
      );
    };
    // an empty line boundary in changed lines: the insertion / deletion starts / ends with it
    const changedBoundary = (threshold: number) => {
      const lines = touchLeft ? lines2 : lines1;
      const changeStart = touchLeft ? range1.end2 : range1.end1;
      const changeEnd = touchLeft ? range2.start2 : range2.start1;
      return toShift(
        nextUnimportant(lines, changeStart, equalForward + 1, threshold),
        prevUnimportant(lines, changeEnd - 1, equalBackward + 1, threshold),
      );
    };
    return (
      unchangedBoundary(0) ??
      changedBoundary(0) ??
      unchangedBoundary(UNIMPORTANT_LINE_CHAR_COUNT) ??
      changedBoundary(UNIMPORTANT_LINE_CHAR_COUNT) ??
      0
    );
  });
}

// --- Word comparison (IntelliJ's ByWordRt.compareAndSplit with LineFragmentSplitter, ported) ---

export interface InlineChunk extends WordChunk {
  /** Equal keys are equal chunks: the word itself, or "\n". */
  readonly key: string;
}

/**
 * The words of a text (ByWordRt.getInlineChunks): runs of letters and digits
 * (anything but ASCII whitespace and punctuation), single characters of
 * scripts written without spaces, and line breaks. Punctuation is matched
 * separately.
 */
export function getInlineChunks(text: string): InlineChunk[] {
  const chunks: InlineChunk[] = [];
  const word = (from: number, to: number): InlineChunk => ({
    offset1: from,
    offset2: to,
    newline: false,
    key: text.slice(from, to),
  });
  let wordStart = -1;
  for (let offset = 0; offset < text.length;) {
    const ch = text.codePointAt(offset)!;
    const n = charCount(ch);
    const alpha = isAlpha(ch);
    if (alpha && !isContinuousScript(ch)) {
      if (wordStart === -1) wordStart = offset;
    } else {
      if (wordStart !== -1) {
        chunks.push(word(wordStart, offset));
        wordStart = -1;
      }
      if (alpha) chunks.push(word(offset, offset + n));
      else if (ch === 10) chunks.push({ offset1: offset, offset2: offset + 1, newline: true, key: "\n" });
    }
    offset += n;
  }
  if (wordStart !== -1) chunks.push(word(wordStart, text.length));
  return chunks;
}

/** Word changes of two texts (ByWordRt.compare). */
export function compareWords(text1: string, text2: string, policy: ComparisonPolicy): readonly Range[] {
  const words1 = getInlineChunks(text1);
  const words2 = getInlineChunks(text2);
  const keys1 = words1.map((w) => w.key);
  const keys2 = words2.map((w) => w.key);
  let wordChanges = diffSequences(keys1, keys2);
  wordChanges = optimizeWordChunks(keys1, keys2, words1, words2, text1, text2, wordChanges);
  const delimiters = matchPunctuation(text1, text2, words1, words2, 0, 0, wordChanges);
  return matchWhitespaces(text1, text2, delimiters, policy).changes;
}

export interface LineBlock {
  /** Changed ranges of the block's texts, relative to `offsets`. */
  readonly fragments: readonly Range[];
  readonly offsets: Range;
  readonly newlines1: number;
  readonly newlines2: number;
}

/** Word changes of a changed line block, split into line blocks (ByWordRt.compareAndSplit). */
export function compareAndSplit(text1: string, text2: string, policy: ComparisonPolicy): LineBlock[] {
  const words1 = getInlineChunks(text1);
  const words2 = getInlineChunks(text2);
  const keys1 = words1.map((w) => w.key);
  const keys2 = words2.map((w) => w.key);
  let wordChanges = diffSequences(keys1, keys2);
  wordChanges = optimizeWordChunks(keys1, keys2, words1, words2, text1, text2, wordChanges);
  const wordBlocks = splitLineFragments(text1, text2, words1, words2, wordChanges);

  const changed = wordChanges.changes;
  let index = 0;
  return wordBlocks.map((block) => {
    const { offsets, words } = block;
    while (index < changed.length) {
      const r = changed[index]!;
      if (r.end1 < words.start1 || r.end2 < words.start2) index++;
      else break;
    }
    const sub = subIterable(changed, words.start1, words.end1, words.start2, words.end2, index);
    const subtext1 = text1.slice(offsets.start1, offsets.end1);
    const subtext2 = text2.slice(offsets.start2, offsets.end2);
    const subwords1 = words1.slice(words.start1, words.end1);
    const subwords2 = words2.slice(words.start2, words.end2);
    const delimiters = matchPunctuation(subtext1, subtext2, subwords1, subwords2, offsets.start1, offsets.start2, sub);
    const iterable = matchWhitespaces(subtext1, subtext2, delimiters, policy);
    return {
      fragments: iterable.changes,
      offsets,
      newlines1: subwords1.filter((w) => w.newline).length,
      newlines2: subwords2.filter((w) => w.newline).length,
    };
  });
}

interface WordBlock {
  readonly words: Range;
  readonly offsets: Range;
}

interface PendingChunk {
  readonly block: WordBlock;
  readonly hasEqualWords: boolean;
  readonly hasWordsInside: boolean;
  readonly isEqualIgnoreWhitespaces: boolean;
}

/**
 * Splits a changed block at matched line breaks and at matched first words of
 * lines (LineFragmentSplitter). Word indexes: -1 is the start of the text,
 * `words.length` its end.
 */
function splitLineFragments(
  text1: string,
  text2: string,
  words1: readonly InlineChunk[],
  words2: readonly InlineChunk[],
  iterable: DiffIterable,
): WordBlock[] {
  const result: WordBlock[] = [];
  let last1 = -1;
  let last2 = -1;
  let pending: PendingChunk | null = null;

  const offset = (words: readonly InlineChunk[], text: string, index: number) =>
    index === -1 ? 0 : index === words.length ? text.length : words[index]!.offset2;

  const createChunk = (start1: number, start2: number, end1: number, end2: number, hasEqualWords: boolean) => {
    const offsets = range(
      offset(words1, text1, start1),
      offset(words1, text1, end1),
      offset(words2, text2, start2),
      offset(words2, text2, end2),
    );
    const words = range(
      Math.max(0, start1 + 1),
      Math.min(end1 + 1, words1.length),
      Math.max(0, start2 + 1),
      Math.min(end2 + 1, words2.length),
    );
    const block = { words, offsets };
    let hasWordsInside = false;
    for (let i = words.start1; i < words.end1 && !hasWordsInside; i++) hasWordsInside = !words1[i]!.newline;
    for (let i = words.start2; i < words.end2 && !hasWordsInside; i++) hasWordsInside = !words2[i]!.newline;
    return {
      block,
      hasEqualWords,
      hasWordsInside,
      isEqualIgnoreWhitespaces: isEqualsIgnoreWhitespacesRange(text1, text2, offsets),
    };
  };

  const shouldMerge = (c1: PendingChunk, c2: PendingChunk) =>
    // lines matched only by '\n'
    (!c1.hasEqualWords && !c2.hasEqualWords) ||
    // whitespace-only changed lines
    (c1.isEqualIgnoreWhitespaces && c2.isEqualIgnoreWhitespaces) ||
    // a block without words in it
    !c1.hasWordsInside ||
    !c2.hasWordsInside;

  const merge = (c1: PendingChunk, c2: PendingChunk): PendingChunk => ({
    block: {
      words: range(c1.block.words.start1, c2.block.words.end1, c1.block.words.start2, c2.block.words.end2),
      offsets: range(c1.block.offsets.start1, c2.block.offsets.end1, c1.block.offsets.start2, c2.block.offsets.end2),
    },
    hasEqualWords: c1.hasEqualWords || c2.hasEqualWords,
    hasWordsInside: c1.hasWordsInside || c2.hasWordsInside,
    isEqualIgnoreWhitespaces: c1.isEqualIgnoreWhitespaces && c2.isEqualIgnoreWhitespaces,
  });

  const addLineChunk = (end1: number, end2: number, hasEqualWords: boolean) => {
    if (last1 > end1 || last2 > end2) return;
    const chunk = createChunk(last1, last2, end1, end2, hasEqualWords);
    if (isEmptyRange(chunk.block.offsets)) return;
    if (pending && shouldMerge(pending, chunk)) pending = merge(pending, chunk);
    else {
      if (pending) result.push(pending.block);
      pending = chunk;
    }
    last1 = end1;
    last2 = end2;
  };

  const firstInLine = (words: readonly InlineChunk[], index: number) => index === 0 || words[index - 1]!.newline;

  let hasEqualWords = false;
  for (const r of unchanged(iterable)) {
    for (let i = 0; i < r.end1 - r.start1; i++) {
      const index1 = r.start1 + i;
      const index2 = r.start2 + i;
      if (words1[index1]!.newline && words2[index2]!.newline) {
        // split by matched newlines
        addLineChunk(index1, index2, hasEqualWords);
        hasEqualWords = false;
      } else {
        if (firstInLine(words1, index1) && firstInLine(words2, index2)) {
          // split by matched first word in line
          addLineChunk(index1 - 1, index2 - 1, hasEqualWords);
          hasEqualWords = false;
        }
        hasEqualWords = true;
      }
    }
  }
  addLineChunk(words1.length, words2.length, hasEqualWords);
  if (pending) result.push((pending as PendingChunk).block);
  return result;
}

/**
 * Matches punctuation between words (AdjustmentPunctuationMatcher): the
 * separators around each pair of matched words are compared by character, so
 * "[ X { A ! B } Y ]" vs "( X ... Y )" compares "[" with "(", "{" + "}" with
 * "..." and "]" with ")".
 */
function matchPunctuation(
  text1: string,
  text2: string,
  words1: readonly InlineChunk[],
  words2: readonly InlineChunk[],
  startShift1: number,
  startShift2: number,
  changes: DiffIterable,
): DiffIterable {
  const len1 = text1.length;
  const len2 = text2.length;
  const builder = new ChangeBuilder(len1, len2);
  const startOffset1 = (i: number) => words1[i]!.offset1 - startShift1;
  const startOffset2 = (i: number) => words2[i]!.offset1 - startShift2;
  const endOffset1 = (i: number) => words1[i]!.offset2 - startShift1;
  const endOffset2 = (i: number) => words2[i]!.offset2 - startShift2;
  let lastStart1 = -1;
  let lastStart2 = -1;
  let lastEnd1 = -1;
  let lastEnd2 = -1;

  const matchRange = (start1: number, start2: number, end1: number, end2: number) => {
    if (start1 === end1 && start2 === end2) return;
    const inner = comparePunctuation(text1.slice(start1, end1), text2.slice(start2, end2));
    for (const r of unchanged(inner))
      builder.markEqual(start1 + r.start1, start2 + r.start2, start1 + r.end1, start2 + r.end2);
  };

  // One sequence compared with two others as if they were one (comparePunctuation2Side).
  const compare2Side = (text: string, text21: string, text22: string): [Range[], Range[]] => {
    const changes = comparePunctuation(text, text21 + text22);
    const ranges1: Range[] = [];
    const ranges2: Range[] = [];
    const split = text21.length;
    for (const r of unchanged(changes)) {
      if (r.end2 <= split) ranges1.push(r);
      else if (r.start2 >= split) ranges2.push(range(r.start1, r.end1, r.start2 - split, r.end2 - split));
      else {
        const len = split - r.start2;
        ranges1.push(range(r.start1, r.start1 + len, r.start2, split));
        ranges2.push(range(r.start1 + len, r.end1, 0, r.end2 - split));
      }
    }
    return [ranges1, ranges2];
  };

  const matchComplexRange = (
    start11: number,
    start12: number,
    end11: number,
    end12: number,
    start21: number,
    start22: number,
    end21: number,
    end22: number,
  ) => {
    if (start11 === start21 && end11 === end21) {
      const [first, second] = compare2Side(
        text1.slice(start11, end11),
        text2.slice(start12, end12),
        text2.slice(start22, end22),
      );
      for (const r of first)
        builder.markEqual(start11 + r.start1, start12 + r.start2, start11 + r.end1, start12 + r.end2);
      for (const r of second)
        builder.markEqual(start11 + r.start1, start22 + r.start2, start11 + r.end1, start22 + r.end2);
    } else if (start12 === start22 && end12 === end22) {
      // mirrored: two left sides against one right side
      const [first, second] = compare2Side(
        text2.slice(start12, end12),
        text1.slice(start11, end11),
        text1.slice(start21, end21),
      );
      for (const r of first)
        builder.markEqual(start11 + r.start2, start12 + r.start1, start11 + r.end2, start12 + r.end1);
      for (const r of second)
        builder.markEqual(start21 + r.start2, start12 + r.start1, start21 + r.end2, start12 + r.end1);
    } else {
      throw new Error("unexpected punctuation ranges");
    }
  };

  const matchForward = (index1: number, index2: number) => {
    lastStart1 = index1 === -1 ? 0 : endOffset1(index1);
    lastStart2 = index2 === -1 ? 0 : endOffset2(index2);
    lastEnd1 = index1 + 1 === words1.length ? len1 : startOffset1(index1 + 1);
    lastEnd2 = index2 + 1 === words2.length ? len2 : startOffset2(index2 + 1);
  };

  const matchBackward = (index1: number, index2: number) => {
    const start1 = index1 === 0 ? 0 : endOffset1(index1 - 1);
    const start2 = index2 === 0 ? 0 : endOffset2(index2 - 1);
    const end1 = index1 === words1.length ? len1 : startOffset1(index1);
    const end2 = index2 === words2.length ? len2 : startOffset2(index2);
    if (lastStart1 === start1 && lastStart2 === start2) {
      // adjacent matched words, match the gap between ("A B" - "A B")
      matchRange(start1, start2, end1, end2);
    } else if (lastStart1 < start1 && lastStart2 < start2) {
      // matched words with unmatched ones between ("A X B" - "A Y B")
      matchRange(lastStart1, lastStart2, lastEnd1, lastEnd2);
      matchRange(start1, start2, end1, end2);
    } else {
      // one side adjacent, the other with unmatched words between ("A B" - "A Y B")
      matchComplexRange(lastStart1, lastStart2, lastEnd1, lastEnd2, start1, start2, end1, end2);
    }
    lastStart1 = lastStart2 = lastEnd1 = lastEnd2 = -1;
  };

  matchForward(-1, -1);
  for (const r of unchanged(changes)) {
    for (let i = 0; i < r.end1 - r.start1; i++) {
      const index1 = r.start1 + i;
      const index2 = r.start2 + i;
      matchBackward(index1, index2);
      builder.markEqual(startOffset1(index1), startOffset2(index2), endOffset1(index1), endOffset2(index2));
      matchForward(index1, index2);
    }
  }
  matchBackward(words1.length, words2.length);
  return builder.finish();
}

/** Whitespace handling of the changes by policy (ByWordRt.matchAdjustmentWhitespaces). */
export function matchWhitespaces(text1: string, text2: string, iterable: DiffIterable, policy: ComparisonPolicy) {
  if (policy === "ignore") return ignoreSpaces(iterable, text1, text2);
  const corrected = defaultSpaces(iterable, text1, text2);
  return policy === "trim" ? trimSpacesChanges(corrected, text1, text2) : corrected;
}

/** Equal whitespace at the edges of a change is unchanged (DefaultCorrector). */
function defaultSpaces(iterable: DiffIterable, text1: string, text2: string): DiffIterable {
  const changes: Range[] = [];
  for (const r of iterable.changes) {
    const endCut = expandWhitespacesBackward(text1, text2, r.start1, r.start2, r.end1, r.end2);
    const startCut = expandWhitespacesForward(text1, text2, r.start1, r.start2, r.end1 - endCut, r.end2 - endCut);
    const expanded = range(r.start1 + startCut, r.end1 - endCut, r.start2 + startCut, r.end2 - endCut);
    if (!isEmptyRange(expanded)) changes.push(expanded);
  }
  return create(changes, text1.length, text2.length);
}

/** Whitespace is matched where possible and ignored where not (IgnoreSpacesCorrector). */
function ignoreSpaces(iterable: DiffIterable, text1: string, text2: string): DiffIterable {
  const changes: Range[] = [];
  for (const r of iterable.changes) {
    const trimmed = trimRange(text1, text2, expandWhitespaces(text1, text2, r));
    if (!isEmptyRange(trimmed) && !isEqualsIgnoreWhitespacesRange(text1, text2, trimmed)) changes.push(trimmed);
  }
  return create(changes, text1.length, text2.length);
}

function isLeadingSpace(text: string, start: number): boolean {
  if (start < 0 || start === text.length || !isSpace(text[start])) return false;
  for (let i = start - 1; i >= 0; i--) {
    if (text[i] === "\n") return true;
    if (!isSpace(text[i])) return false;
  }
  return true;
}

function isTrailingSpace(text: string, end: number): boolean {
  if (end < 0 || end === text.length || !isSpace(text[end])) return false;
  for (let i = end; i < text.length; i++) {
    if (text[i] === "\n") return true;
    if (!isSpace(text[i])) return false;
  }
  return true;
}

const isLeadingTrailingSpace = (text: string, i: number) => isLeadingSpace(text, i) || isTrailingSpace(text, i);

/** Leading and trailing whitespace of lines is not a change (TrimSpacesCorrector). */
function trimSpacesChanges(iterable: DiffIterable, text1: string, text2: string): DiffIterable {
  const changes: Range[] = [];
  for (const r of iterable.changes) {
    let { start1, start2, end1, end2 } = r;
    if (isLeadingTrailingSpace(text1, start1)) start1 = trimStart(text1, start1, end1);
    if (isLeadingTrailingSpace(text1, end1 - 1)) end1 = trimEnd(text1, start1, end1);
    if (isLeadingTrailingSpace(text2, start2)) start2 = trimStart(text2, start2, end2);
    if (isLeadingTrailingSpace(text2, end2 - 1)) end2 = trimEnd(text2, start2, end2);
    const trimmed = range(start1, end1, start2, end2);
    if (!isEmptyRange(trimmed) && !isEqualsRange(text1, text2, trimmed)) changes.push(trimmed);
  }
  return create(changes, text1.length, text2.length);
}

// --- Line comparison (IntelliJ's ByLineRt with SmartLineChangeCorrector, ported) ---

interface Line extends LineInfo {
  readonly content: string;
  /** The key ignoring whitespace. */
  readonly iwKey: string;
}

function toLine(content: string, policy: ComparisonPolicy): Line {
  let nonSpaceChars = 0;
  for (let i = 0; i < content.length; i++) if (!isSpace(content[i])) nonSpaceChars++;
  const iwKey = lineKey(content, "ignore");
  return { content, key: policy === "ignore" ? iwKey : lineKey(content, policy), iwKey, nonSpaceChars };
}

/** Line changes between two lists of line texts (without line breaks). */
export function compareLines(
  lines1: readonly string[],
  lines2: readonly string[],
  policy: ComparisonPolicy,
): DiffIterable {
  const l1 = lines1.map((l) => toLine(l, policy));
  const l2 = lines2.map((l) => toLine(l, policy));
  const iw1 = l1.map((l) => l.iwKey);
  const iw2 = l2.map((l) => l.iwKey);
  if (policy === "ignore") {
    const changes = optimizeLineChunks(l1, l2, compareSmart(l1, l2, iw1, iw2));
    const keys1 = l1.map((l) => l.key);
    const keys2 = l2.map((l) => l.key);
    const expanded: Range[] = [];
    for (const c of changes.changes) {
      const r = expandEqual(keys1, keys2, c.start1, c.start2, c.end1, c.end2);
      if (!isEmptyRange(r)) expanded.push(r);
    }
    return create(expanded, l1.length, l2.length);
  }
  const iwChanges = optimizeLineChunks(l1, l2, compareSmart(l1, l2, iw1, iw2));
  return correctChangesSecondStep(l1, l2, iwChanges);
}

/**
 * Matches lines ignoring the unimportant ones, then compares the gaps between
 * the matches with all lines (compareSmart + SmartLineChangeCorrector).
 */
function compareSmart(
  lines1: readonly Line[],
  lines2: readonly Line[],
  keys1: string[],
  keys2: string[],
): DiffIterable {
  const big = (lines: readonly Line[]) => {
    const indexes: number[] = [];
    lines.forEach((l, i) => l.nonSpaceChars > UNIMPORTANT_LINE_CHAR_COUNT && indexes.push(i));
    return indexes;
  };
  const indexes1 = big(lines1);
  const indexes2 = big(lines2);
  const changes = diffSequences(
    indexes1.map((i) => keys1[i]!),
    indexes2.map((i) => keys2[i]!),
  );
  const builder = new ChangeBuilder(lines1.length, lines2.length);
  const matchGap = (start1: number, end1: number, start2: number, end2: number) => {
    const expand = expandEqual(keys1, keys2, start1, start2, end1, end2);
    const inner = diffSequences(keys1.slice(expand.start1, expand.end1), keys2.slice(expand.start2, expand.end2));
    builder.markEqual(start1, start2, expand.start1, expand.start2);
    for (const r of unchanged(inner))
      builder.markEqualCount(expand.start1 + r.start1, expand.start2 + r.start2, r.end1 - r.start1);
    builder.markEqual(expand.end1, expand.end2, end1, end2);
  };
  let last1 = 0;
  let last2 = 0;
  for (const r of unchanged(changes)) {
    for (let i = 0; i < r.end1 - r.start1; i++) {
      const start1 = indexes1[r.start1 + i]!;
      const start2 = indexes2[r.start2 + i]!;
      matchGap(last1, start1, last2, start2);
      builder.markEqual(start1, start2, start1 + 1, start2 + 1);
      last1 = start1 + 1;
      last2 = start2 + 1;
    }
  }
  matchGap(last1, lines1.length, last2, lines2.length);
  return builder.finish();
}

/**
 * Fixes lines matched ignoring whitespace but not equal under the policy
 * (ByLineRt.correctChangesSecondStep). Equal lines stay matched, unmatched
 * stay unmatched; for whitespace-equal runs the alignment with the most equal
 * pairs wins, so ".{ ..{ ...{" vs "..{ ...{" matches the last two.
 */
function correctChangesSecondStep(
  lines1: readonly Line[],
  lines2: readonly Line[],
  changes: DiffIterable,
): DiffIterable {
  const builder = new ExpandChangeBuilder(
    lines1.map((l) => l.key),
    lines2.map((l) => l.key),
  );
  const equal = (i1: number, i2: number) => lines1[i1]!.key === lines2[i2]!.key;
  let sample: string | null = null;
  let last1 = 0;
  let last2 = 0;

  const alignExactMatching = (sub1: number[], sub2: number[]) => {
    const n = Math.max(sub1.length, sub2.length);
    // brute force over the combinations: limit the search space
    if (n > 10 || sub1.length === sub2.length) {
      for (let i = 0; i < Math.min(sub1.length, sub2.length); i++)
        if (equal(sub1[i]!, sub2[i]!)) builder.markEqual(sub1[i]!, sub2[i]!);
      return;
    }
    if (sub1.length < sub2.length) {
      const matching = bestMatchingAlignment(sub1, sub2, equal);
      for (let i = 0; i < sub1.length; i++) {
        const index2 = sub2[matching[i]!]!;
        if (equal(sub1[i]!, index2)) builder.markEqual(sub1[i]!, index2);
      }
    } else {
      const matching = bestMatchingAlignment(sub2, sub1, (i2, i1) => equal(i1, i2));
      for (let i = 0; i < sub2.length; i++) {
        const index1 = sub1[matching[i]!]!;
        if (equal(index1, sub2[i]!)) builder.markEqual(index1, sub2[i]!);
      }
    }
  };

  const flush = (line1: number, line2: number) => {
    if (sample === null) return;
    const start1 = Math.max(last1, builder.index1);
    const start2 = Math.max(last2, builder.index2);
    const sub1: number[] = [];
    const sub2: number[] = [];
    for (let i = start1; i < line1; i++)
      if (lines1[i]!.iwKey === sample) {
        sub1.push(i);
        last1 = i + 1;
      }
    for (let i = start2; i < line2; i++)
      if (lines2[i]!.iwKey === sample) {
        sub2.push(i);
        last2 = i + 1;
      }
    alignExactMatching(sub1, sub2);
    sample = null;
  };

  for (const r of unchanged(changes)) {
    for (let i = 0; i < r.end1 - r.start1; i++) {
      const index1 = r.start1 + i;
      const index2 = r.start2 + i;
      if (sample === lines1[index1]!.iwKey) continue;
      flush(index1, index2);
      if (equal(index1, index2)) builder.markEqual(index1, index2);
      else sample = lines1[index1]!.iwKey;
    }
  }
  flush(changes.length1, changes.length2);
  return builder.finish();
}

/** The combination of `sub2` positions for `sub1` with the most equal pairs (getBestMatchingAlignment). */
function bestMatchingAlignment(sub1: number[], sub2: number[], equal: (i1: number, i2: number) => boolean): number[] {
  const size = sub1.length;
  const comb = new Array<number>(size).fill(0);
  let best = Array.from({ length: size }, (_, i) => i);
  let bestWeight = 0;
  const combinations = (start: number, n: number, k: number) => {
    if (k === size) {
      let weight = 0;
      for (let i = 0; i < size; i++) if (equal(sub1[i]!, sub2[comb[i]!]!)) weight++;
      if (weight > bestWeight) {
        bestWeight = weight;
        best = [...comb];
      }
      return;
    }
    for (let i = start; i <= n; i++) {
      comb[k] = i;
      combinations(i + 1, n, k + 1);
    }
  };
  combinations(0, sub2.length - 1, 0);
  return best;
}

// --- The entry points the Compare window uses (ComparisonManagerImpl, ported) ---

export interface LineFragment {
  readonly startLine1: number;
  readonly endLine1: number;
  readonly startLine2: number;
  readonly endLine2: number;
  /** Text offsets; the end includes the last line's line break, when it has one. */
  readonly startOffset1: number;
  readonly endOffset1: number;
  readonly startOffset2: number;
  readonly endOffset2: number;
  /**
   * Changed ranges inside the fragment, relative to its start offsets; null
   * when not computed (by-line highlighting, or a block too big to compare).
   */
  readonly inner: readonly Range[] | null;
}

export interface CompareOptions {
  policy: ComparisonPolicy;
  /** Compare changed blocks by words ("Highlight words"). */
  words: boolean;
  /** Compare changed blocks by characters. */
  characters?: boolean;
  /** Drop leading / trailing whitespace-only blocks ("Ignore whitespaces and empty lines"). */
  trimChunks?: boolean;
  /** Keep the line blocks words split a change into ("Highlight split changes"). */
  split?: boolean;
}

/** Do not compare by words after that many blocks were too big (DiffConfig.MAX_BAD_LINES). */
const MAX_BAD_LINES = 3;

class LineOffsets {
  private readonly starts: number[] = [0];

  constructor(readonly text: string) {
    for (let i = text.indexOf("\n"); i >= 0; i = text.indexOf("\n", i + 1)) this.starts.push(i + 1);
  }

  get lineCount() {
    return this.starts.length;
  }

  lineStart(line: number) {
    return this.starts[line]!;
  }

  lineEnd(line: number, includeNewline = false) {
    if (line === this.starts.length - 1) return this.text.length;
    return this.starts[line + 1]! - (includeNewline ? 0 : 1);
  }

  lines(): string[] {
    return this.starts.map((_, i) => this.text.slice(this.lineStart(i), this.lineEnd(i)));
  }

  /** Offsets of lines `[start, end)` (ComparisonManagerImpl.getOffsets). */
  offsets(start: number, end: number): [number, number] {
    if (start === end) {
      const offset = start < this.lineCount ? this.lineStart(start) : this.lineEnd(this.lineCount - 1, true);
      return [offset, offset];
    }
    return [this.lineStart(start), this.lineEnd(end - 1, true)];
  }
}

/** Line fragments of two texts with their inner word changes, as IDEA's diff viewer computes them. */
export function compareTexts(text1: string, text2: string, options: CompareOptions) {
  const { policy } = options;
  const raw = compareLineFragments(text1, text2, policy);
  const fragments = processBlocks(
    options.words || options.characters ? innerFragments(raw, text1, text2, policy, options.characters) : raw,
    text1,
    text2,
    policy,
    !options.split,
    !!options.trimChunks,
  );
  return { fragments };
}

/** Changed lines (ComparisonManagerImpl.compareLines). */
export function compareLineFragments(text1: string, text2: string, policy: ComparisonPolicy): LineFragment[] {
  const offsets1 = new LineOffsets(text1);
  const offsets2 = new LineOffsets(text2);
  return compareLines(offsets1.lines(), offsets2.lines(), policy).changes.map((r) => {
    const [startOffset1, endOffset1] = offsets1.offsets(r.start1, r.end1);
    const [startOffset2, endOffset2] = offsets2.offsets(r.start2, r.end2);
    return {
      startLine1: r.start1,
      endLine1: r.end1,
      startLine2: r.start2,
      endLine2: r.end2,
      startOffset1,
      endOffset1,
      startOffset2,
      endOffset2,
      inner: null,
    };
  });
}

/** Changed lines split into line blocks with their word changes (ComparisonManagerImpl.compareLinesInner). */
export function compareLinesInner(text1: string, text2: string, policy: ComparisonPolicy): LineFragment[] {
  return innerFragments(compareLineFragments(text1, text2, policy), text1, text2, policy);
}

function innerFragments(
  fragments: readonly LineFragment[],
  text1: string,
  text2: string,
  policy: ComparisonPolicy,
  characters = false,
): LineFragment[] {
  const out: LineFragment[] = [];
  let tooBig = 0;
  for (const f of fragments) {
    const sub1 = text1.slice(f.startOffset1, f.endOffset1);
    const sub2 = text2.slice(f.startOffset2, f.endOffset2);
    if (f.startLine1 === f.endLine1 || f.startLine2 === f.endLine2) {
      // insertion / deletion
      out.push(isEqualTexts(sub1, sub2, policy) ? { ...f, inner: [] } : f);
      continue;
    }
    if (tooBig >= MAX_BAD_LINES) {
      out.push(f);
      continue;
    }
    try {
      if (characters) {
        const matches = compareNonWhitespaceCharacters(sub1, sub2);
        out.push({ ...f, inner: matchWhitespaces(sub1, sub2, matches, policy).changes });
        continue;
      }
      const blocks = compareAndSplit(sub1, sub2, policy);
      let line1 = f.startLine1;
      let line2 = f.startLine2;
      blocks.forEach((block, i) => {
        // the last block ends with the fragment, whatever its last line
        const last = i === blocks.length - 1;
        const endLine1 = last ? f.endLine1 : line1 + block.newlines1;
        const endLine2 = last ? f.endLine2 : line2 + block.newlines2;
        out.push({
          startLine1: line1,
          endLine1,
          startLine2: line2,
          endLine2,
          startOffset1: f.startOffset1 + block.offsets.start1,
          endOffset1: f.startOffset1 + block.offsets.end1,
          startOffset2: f.startOffset2 + block.offsets.start2,
          endOffset2: f.startOffset2 + block.offsets.end2,
          inner: block.fragments,
        });
        line1 = endLine1;
        line2 = endLine2;
      });
    } catch (e) {
      if (!(e instanceof DiffTooBigError)) throw e;
      out.push(f);
      tooBig++;
    }
  }
  return out;
}

const adjoining = (before: LineFragment, after: LineFragment) =>
  before.endLine1 === after.startLine1 &&
  before.endLine2 === after.startLine2 &&
  before.endOffset1 === after.startOffset1 &&
  before.endOffset2 === after.startOffset2;

/** Squashes adjoining fragments and trims whitespace-only ones at their edges (processBlocks). */
export function processBlocks(
  fragments: LineFragment[],
  text1: string,
  text2: string,
  policy: ComparisonPolicy,
  squash: boolean,
  trim: boolean,
): LineFragment[] {
  if ((!squash && !trim) || !fragments.length) return fragments;
  const out: LineFragment[] = [];
  let start = 0;
  for (let i = 1; i <= fragments.length; i++) {
    if (i < fragments.length && adjoining(fragments[i - 1]!, fragments[i]!)) continue;
    out.push(...processAdjoining(fragments.slice(start, i), text1, text2, policy, squash, trim));
    start = i;
  }
  return out;
}

function processAdjoining(
  fragments: LineFragment[],
  text1: string,
  text2: string,
  policy: ComparisonPolicy,
  squash: boolean,
  trim: boolean,
): LineFragment[] {
  let start = 0;
  let end = fragments.length;
  if (trim && policy === "ignore") {
    const ignorable = (f: LineFragment) =>
      (f.inner !== null && f.inner.length === 0) ||
      stripSpaces(text1.slice(f.startOffset1, f.endOffset1)) === stripSpaces(text2.slice(f.startOffset2, f.endOffset2));
    while (start < end && ignorable(fragments[start]!)) start++;
    while (start < end && ignorable(fragments[end - 1]!)) end--;
  }
  if (start === end) return [];
  return squash ? [doSquash(fragments.slice(start, end))] : fragments.slice(start, end);
}

function doSquash(fragments: LineFragment[]): LineFragment {
  if (fragments.length === 1) return fragments[0]!;
  const first = fragments[0]!;
  const last = fragments[fragments.length - 1]!;
  const inner: Range[] = [];
  for (const f of fragments) {
    const shift1 = f.startOffset1 - first.startOffset1;
    const shift2 = f.startOffset2 - first.startOffset2;
    const own = f.inner ?? [
      { start1: 0, end1: f.endOffset1 - f.startOffset1, start2: 0, end2: f.endOffset2 - f.startOffset2 },
    ];
    for (const r of own) {
      const prev = inner[inner.length - 1];
      if (prev && prev.end1 === r.start1 + shift1 && prev.end2 === r.start2 + shift2)
        inner[inner.length - 1] = {
          start1: prev.start1,
          end1: r.end1 + shift1,
          start2: prev.start2,
          end2: r.end2 + shift2,
        };
      else
        inner.push({
          start1: r.start1 + shift1,
          end1: r.end1 + shift1,
          start2: r.start2 + shift2,
          end2: r.end2 + shift2,
        });
    }
  }
  return {
    startLine1: first.startLine1,
    endLine1: last.endLine1,
    startLine2: first.startLine2,
    endLine2: last.endLine2,
    startOffset1: first.startOffset1,
    endOffset1: last.endOffset1,
    startOffset2: first.startOffset2,
    endOffset2: last.endOffset2,
    inner,
  };
}

// --- The rows the Compare window draws ---

/** One drawn row of a side-by-side diff, the shape the Compare window's panes render. */
export type IdeaRowKind = "same" | "added" | "deleted" | "modified";

export interface IdeaDiffRow {
  /** 0-based line number on the left (the revision), or null where that side has none. */
  left: number | null;
  /** 0-based line number on the right (the working tree), or null where that side has none. */
  right: number | null;
  leftText: string;
  rightText: string;
  kind: IdeaRowKind;
  /**
   * Changed word ranges inside the row pair, relative to each side's line
   * start: `[start1, end1)` of the left text, `[start2, end2)` of the right,
   * the word highlighting the reference draws. Empty when the comparison
   * computed no inner changes for the pair.
   */
  inner: readonly Range[];
}

const lineStartsOf = (lines: readonly string[]): number[] => {
  const starts: number[] = [0];
  for (let i = 0; i < lines.length - 1; i++) starts.push(starts[i]! + lines[i]!.length + 1);
  return starts;
};

/** The part of `[from, to)` that lies inside `[lineStart, lineEnd)`, relative to the line start; null when empty. */
const clipToLine = (from: number, to: number, lineStart: number, lineEnd: number): Range | null => {
  const start = Math.max(from, lineStart) - lineStart;
  const end = Math.min(to, lineEnd) - lineStart;
  return end > start ? { start1: start, end1: end, start2: start, end2: end } : null;
};

/**
 * The side-by-side rows of IDEA's comparison of two texts: an unchanged run
 * pairs both sides row for row, a fragment wider on one side leaves the
 * shorter side blank, and each fragment's inner word ranges are clipped to
 * the row pair's own lines, so a changed word highlights where it sits.
 * Falls back to the plain line fragments (word comparison off) on a diff too
 * big to compare, so the view stays usable.
 */
export function ideaDiffRows(oldText: string, newText: string): IdeaDiffRow[] {
  let compared: { fragments: LineFragment[] };
  try {
    compared = compareTexts(oldText, newText, { policy: "default", words: true });
  } catch (e) {
    if (!(e instanceof DiffTooBigError)) throw e;
    compared = { fragments: compareLineFragments(oldText, newText, "default") };
  }
  const oldLines = oldText.split("\n");
  const newLines = newText.split("\n");
  const oldStarts = lineStartsOf(oldLines);
  const newStarts = lineStartsOf(newLines);
  const NO_MARKS: readonly Range[] = [];
  const rows: IdeaDiffRow[] = [];
  let left = 0;
  let right = 0;
  const same = (count: number) => {
    for (let i = 0; i < count; i++) {
      rows.push({
        left,
        right,
        leftText: oldLines[left] ?? "",
        rightText: newLines[right] ?? "",
        kind: "same",
        inner: NO_MARKS,
      });
      left++;
      right++;
    }
  };
  for (const f of compared.fragments) {
    const fLeft = Math.max(f.startLine1, left);
    const fRight = Math.max(f.startLine2, right);
    same(Math.min(fLeft - left, fRight - right));
    const oldCount = Math.max(f.endLine1 - fLeft, 0);
    const newCount = Math.max(f.endLine2 - fRight, 0);
    const span = Math.max(oldCount, newCount);
    const inner = f.inner ?? [];
    for (let i = 0; i < span; i++) {
      const hasLeft = i < oldCount;
      const hasRight = i < newCount;
      const rowLeft = fLeft + i;
      const rowRight = fRight + i;
      let marks: readonly Range[] = NO_MARKS;
      if (hasLeft && hasRight && inner.length) {
        const lineStart1 = oldStarts[rowLeft] ?? 0;
        const lineEnd1 = lineStart1 + (oldLines[rowLeft]?.length ?? 0);
        const lineStart2 = newStarts[rowRight] ?? 0;
        const lineEnd2 = lineStart2 + (newLines[rowRight]?.length ?? 0);
        const clipped: Range[] = [];
        for (const r of inner) {
          const mark1 = clipToLine(f.startOffset1 + r.start1, f.startOffset1 + r.end1, lineStart1, lineEnd1);
          const mark2 = clipToLine(f.startOffset2 + r.start2, f.startOffset2 + r.end2, lineStart2, lineEnd2);
          // A change the pair's lines do not carry sits on another row pair.
          if (!mark1 && !mark2) continue;
          clipped.push({
            start1: mark1?.start1 ?? mark2!.start1,
            end1: mark1?.end1 ?? mark2!.end1,
            start2: mark2?.start2 ?? mark1!.start2,
            end2: mark2?.end2 ?? mark1!.end2,
          });
        }
        marks = clipped;
      }
      rows.push({
        left: hasLeft ? rowLeft : null,
        right: hasRight ? rowRight : null,
        leftText: hasLeft ? (oldLines[rowLeft] ?? "") : "",
        rightText: hasRight ? (newLines[rowRight] ?? "") : "",
        kind: hasLeft && hasRight ? "modified" : hasRight ? "added" : "deleted",
        inner: marks,
      });
    }
    left = Math.max(left, fLeft + oldCount);
    right = Math.max(right, fRight + newCount);
  }
  same(Math.min(oldLines.length - left, newLines.length - right));
  // Extra lines on one side only: the trailing stretch the fragments did not cover.
  while (left < oldLines.length || right < newLines.length) {
    const hasLeft = left < oldLines.length;
    const hasRight = right < newLines.length;
    if (hasLeft && hasRight) {
      rows.push({
        left,
        right,
        leftText: oldLines[left] ?? "",
        rightText: newLines[right] ?? "",
        kind: "modified",
        inner: NO_MARKS,
      });
    } else {
      rows.push({
        left: hasLeft ? left : null,
        right: hasRight ? right : null,
        leftText: hasLeft ? (oldLines[left] ?? "") : "",
        rightText: hasRight ? (newLines[right] ?? "") : "",
        kind: hasLeft ? "deleted" : "added",
        inner: NO_MARKS,
      });
    }
    if (hasLeft) left++;
    if (hasRight) right++;
  }
  return rows;
}

/** How many lines each side adds and removes, for the pane's count line. */
export function ideaDiffCounts(rows: readonly IdeaDiffRow[]): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const row of rows) {
    if (row.right !== null && row.left === null) added += 1;
    if (row.left !== null && row.right === null) removed += 1;
  }
  return { added, removed };
}
