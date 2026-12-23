// How the answers of the backend are taken.

import type { AppError } from './types';

export function toAppError(error: unknown): AppError {
  if (typeof error === 'object' && error !== null && 'message' in error && 'code' in error) {
    return error as AppError;
  }
  return { code: 'interno', message: 'Errore interno imprevisto.' };
}

/** Of several questions of a kind, only the answer to the last one counts. */
export class Latest {
  #asked = 0;

  /** Undefined if meanwhile there was another question, also if this one failed. */
  async ask<T>(question: () => Promise<T>): Promise<T | undefined> {
    const mine = ++this.#asked;
    try {
      const answer = await question();
      return mine === this.#asked ? answer : undefined;
    } catch (error) {
      if (mine === this.#asked) throw error;
      return undefined;
    }
  }
}
