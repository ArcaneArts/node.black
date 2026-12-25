// Undo for what is typed into a grid, step by step and back again, the way a
// spreadsheet does it. The core can undo any change as well, one at a time.

interface Undoable {
  undo: () => void;
  /** Fails if the change was refused. */
  done?: Promise<unknown>;
}
interface Step {
  does: () => Undoable;
  undo: () => void;
}
const MOST = 100;

export class Steps {
  private done: Step[] = [];
  private undone: Step[] = [];

  /** What it gives back is undone through here as well. So after "Undo" in a
   * notice, Command+Z takes the step before that one. */
  do<T extends Undoable>(does: () => T): T {
    this.undone = [];
    const [now, step] = this.start(does);
    return { ...now, undo: () => this.take(step) };
  }
  undo(): boolean {
    const last = this.done.at(-1);
    if (last) this.take(last);
    return last !== undefined;
  }
  redo(): boolean {
    const next = this.undone.pop();
    if (next) this.start(next.does);
    return next !== undefined;
  }

  private start<T extends Undoable>(does: () => T): [T, Step] {
    const now = does();
    const step: Step = { does, undo: now.undo };
    this.done = [...this.done.slice(1 - MOST), step];
    // What was refused never happened, so there is nothing to take back.
    now.done?.catch(() => { this.done = this.done.filter((one) => one !== step); });
    return [now, step];
  }
  /** Each step goes once, whoever asks for it. */
  private take(step: Step): void {
    if (!this.done.includes(step)) return;
    this.done = this.done.filter((one) => one !== step);
    step.undo();
    this.undone.push(step);
  }
}
