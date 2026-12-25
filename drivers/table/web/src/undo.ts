// Undo for what is typed into a grid, step by step and back again, the way a
// spreadsheet does it. The core can undo any change as well, one at a time.

interface Step {
  does: () => { undo: () => void };
  undo: () => void;
}
const MOST = 100;

export class Steps {
  private done: Step[] = [];
  private undone: Step[] = [];

  do<T extends { undo: () => void }>(does: () => T): T {
    const now = does();
    this.done = [...this.done.slice(1 - MOST), { does, undo: now.undo }];
    this.undone = [];
    return now;
  }
  undo(): boolean {
    const last = this.done.pop();
    if (!last) return false;
    last.undo();
    this.undone.push(last);
    return true;
  }
  redo(): boolean {
    const next = this.undone.pop();
    if (!next) return false;
    this.done.push({ does: next.does, undo: next.does().undo });
    return true;
  }
}
