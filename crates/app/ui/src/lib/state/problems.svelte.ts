// What goes wrong, and how the user is told.

import { toAppError } from '../answers';
import type { Parts } from './parts';

export class Problems {
  /** Something went wrong and the user was not told elsewhere. */
  current: string | undefined = $state();
  /** Something was done, but there is something to know about it. */
  warning: string | undefined = $state();

  readonly #parts: Parts;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** Undefined if the action fails: then the user is told. */
  async guard<T>(action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (error) {
      this.report(error);
      return undefined;
    }
  }

  report(error: unknown): void {
    const { library, list } = this.#parts;
    const { code, message } = toAppError(error);
    if (code !== 'nessuna_cartella') {
      this.current = message;
      return;
    }
    // The state of the library says it better, and offers the remedy.
    list.listed = false;
    library.load().then(
      () => {
        if (!library.state?.folderProblem) this.current = message;
      },
      () => (this.current = message),
    );
  }
}
