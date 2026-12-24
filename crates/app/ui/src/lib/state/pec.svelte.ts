// The PEC mailboxes and the download from them. The password of a mailbox only
// goes through here, to the backend: it is never kept.

import { Latest } from '../answers';
import { formatCount } from '../format';
import type { Mailbox, MailboxInput, PecProgress, PecResult, PecState, Removal } from '../types';
import type { Parts } from './parts';

/** Minutes between two downloads, if it was not chosen: as in the backend. */
const DEFAULT_INTERVAL = 15;
const MAX_INTERVAL = 1440;

/** Least time between two questions, during a scan, whether a download has started. */
const ASK_MS = 1000;

/** How long the notice of the new invoices stays. */
const NOTICE_MS = 8000;

/** The minutes, 0 for never; undefined if the setting makes no sense. */
export function parseInterval(setting: string | undefined): number | undefined {
  if (setting === undefined || !/^\d+$/.test(setting)) return undefined;
  const minutes = Number(setting);
  return minutes <= MAX_INTERVAL ? minutes : undefined;
}

/** The results of the mailboxes that have none among the `newer`. */
function without(results: PecResult[], newer: PecResult[]): PecResult[] {
  return results.filter((old) => !newer.some(({ mailboxId }) => mailboxId === old.mailboxId));
}

export class PecPart {
  /** By name; undefined until the backend has answered. */
  mailboxes: Mailbox[] | undefined = $state.raw();
  /** From the click, or from when a download that started by itself is noticed. */
  fetching = $state(false);
  /** It was asked to stop, and has not yet. */
  stopping = $state(false);
  /** Undefined also while the list is brought up to date, before the first message. */
  progress: PecProgress | undefined = $state.raw();
  /** How many invoices are new. It goes by itself. */
  notice: string | undefined = $state();
  /** The last one of each mailbox, until it is closed. */
  problems: PecResult[] = $state.raw([]);
  /**
   * The mailboxes with messages that were skipped, and how many in all, until each is closed or
   * downloaded again from the start. Other downloads do not ask for them again, so they stay also
   * if none is skipped.
   */
  skipped: PecResult[] = $state.raw([]);
  interval = $state(DEFAULT_INTERVAL);

  readonly #parts: Parts;
  readonly #listed = new Latest();
  /** Times that `fetching` was told by something else than `#sync`. */
  #changes = 0;
  /** Whether the end of a download was told. */
  #ended = false;
  /** When it was last asked during a scan. */
  #asked = -Infinity;
  /** The question that starts a download, until it is answered. */
  #starting: Promise<void> | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** The mailboxes, whether a download is running, and what the last one said. */
  async load(): Promise<void> {
    // The keychain can make the mailboxes wait.
    const last = this.#sync().then((state) => {
      // If a download has ended meanwhile, these are its results: they were told already.
      if (state && !this.#ended) this.#tell(state.lastResults);
    });
    await Promise.all([last, this.loadMailboxes()]);
  }

  async loadMailboxes(): Promise<void> {
    const mailboxes = await this.#listed.ask(() => this.#parts.api.mailboxes());
    if (!mailboxes) return;
    this.mailboxes = mailboxes;
    this.problems = this.problems.filter(({ mailboxId }) => !this.#isGone(mailboxId));
    this.skipped = this.skipped.filter(({ mailboxId }) => !this.#isGone(mailboxId));
  }

  /** Asks whether a download is running. Undefined if meanwhile it was told otherwise. */
  async #sync(): Promise<PecState | undefined> {
    for (;;) {
      const changes = this.#changes;
      const state = await this.#parts.api.pecState();
      if (this.#starting) return undefined;
      if (changes !== this.#changes) continue;
      this.#set(state.fetching);
      return state;
    }
  }

  #set(fetching: boolean): void {
    this.fetching = fetching;
    if (fetching) return;
    this.progress = undefined;
    this.stopping = false;
  }

  /**
   * Nobody tells that a download has started by itself, which it does with a scan: its own, or
   * one that was already going on. So it is asked now and then during a scan, and at its end.
   */
  onScan(ended: boolean): void {
    if (this.fetching || (!ended && performance.now() - this.#asked < ASK_MS)) return;
    this.#asked = performance.now();
    // If there is no answer, the progress will tell.
    this.#sync().catch(() => {});
  }

  onProgress(progress: PecProgress): void {
    if (this.#isGone(progress.mailboxId)) return;
    if (!this.fetching) this.#changes++;
    this.fetching = true;
    this.progress = progress;
  }

  onFinished(results: PecResult[]): void {
    this.#changes++;
    this.#ended = true;
    this.#set(false);
    const known = results.filter(({ mailboxId }) => !this.#isGone(mailboxId));
    this.#tell(known);
    // Their passwords were read. Asking the keychain again could make it ask the user, at each download.
    const read = new Set(known.filter((result) => !result.problem && !result.interrupted).map((result) => result.mailboxId));
    this.mailboxes = this.mailboxes?.map((mailbox) => (read.has(mailbox.id) ? { ...mailbox, hasPassword: true } : mailbox));
  }

  /** What is heard of a mailbox after a reset does not matter any more. */
  #isGone(mailboxId: number): boolean {
    return this.mailboxes !== undefined && !this.mailboxes.some(({ id }) => id === mailboxId);
  }

  #tell(results: PecResult[]): void {
    const saved = results.reduce((sum, result) => sum + result.saved, 0);
    if (saved > 0) {
      this.closeNotice();
      this.notice = saved === 1 ? '1 nuova fattura scaricata' : `${formatCount(saved)} nuove fatture scaricate`;
      this.#timer = setTimeout(() => this.closeNotice(), NOTICE_MS);
    }
    // A download that was stopped may not have reached the mailbox, or what was wrong with it.
    const whole = results.filter(({ problem, interrupted }) => problem === undefined && !interrupted);
    const failed = results.filter(({ problem }) => problem !== undefined);
    this.problems = [...without(this.problems, [...failed, ...whole]), ...failed];
    // With a problem the numbers are not known.
    for (const result of results) {
      if (result.problem !== undefined || result.skipped === 0) continue;
      const before = this.skipped.find(({ mailboxId }) => mailboxId === result.mailboxId);
      const total = { ...result, skipped: result.skipped + (before?.skipped ?? 0) };
      this.skipped = before
        ? this.skipped.map((old) => (old === before ? total : old))
        : [...this.skipped, total];
    }
  }

  closeNotice(): void {
    clearTimeout(this.#timer);
    this.notice = undefined;
  }

  closeProblem(mailboxId: number): void {
    this.problems = this.problems.filter((result) => result.mailboxId !== mailboxId);
  }

  closeSkipped(mailboxId: number): void {
    this.skipped = this.skipped.filter((result) => result.mailboxId !== mailboxId);
  }

  /** Downloads from all the active mailboxes. */
  async fetch(): Promise<void> {
    const { api, problems } = this.#parts;
    await problems.guard(() => this.#start(() => api.fetchPec()));
  }

  /** Fails if it cannot start. */
  async refetchAll(mailboxId: number): Promise<void> {
    await this.#start(async () => {
      await this.#parts.api.refetchAll(mailboxId);
      // They are asked for again: those skipped again will be told.
      this.closeSkipped(mailboxId);
    });
  }

  async #start(command: () => Promise<void>): Promise<void> {
    if (this.#starting) return;
    this.closeNotice();
    this.#changes++;
    this.#set(true);
    const starting = (this.#starting = command());
    try {
      await starting;
    } catch (error) {
      this.#starting = undefined;
      // It is not running, unless it was refused because another one is.
      this.#set(false);
      await this.#sync().catch(() => {});
      throw error;
    }
    this.#starting = undefined;
    // It may have ended already. If there is no answer, its end will be told.
    await this.#sync().catch(() => {});
  }

  /** `onFinished` tells when it has stopped, which can take some seconds. */
  async cancel(): Promise<void> {
    const { api, problems } = this.#parts;
    this.stopping = true;
    // Before it has started there would be nothing to stop.
    await this.#starting?.catch(() => {});
    const done = await problems.guard(async () => {
      await api.cancelFetch();
      return true;
    });
    if (!done) this.stopping = false;
  }

  async save(input: MailboxInput): Promise<Mailbox> {
    const mailbox = await this.#parts.api.saveMailbox(input);
    await this.#change((others) =>
      [...others.filter(({ id }) => id !== mailbox.id), mailbox].sort((a, b) => a.name.localeCompare(b.name, 'it')),
    );
    return mailbox;
  }

  async delete(id: number): Promise<Removal> {
    const removal = await this.#parts.api.deleteMailbox(id);
    this.closeProblem(id);
    this.closeSkipped(id);
    await this.#change((all) => all.filter((mailbox) => mailbox.id !== id));
    return removal;
  }

  /** The list without asking for it again: it can take the keychain some time. */
  async #change(change: (mailboxes: Mailbox[]) => Mailbox[]): Promise<void> {
    if (!this.mailboxes) return this.loadMailboxes();
    // An answer on its way is older.
    this.#forgetAnswers();
    this.mailboxes = change(this.mailboxes);
  }

  #forgetAnswers(): void {
    void this.#listed.ask(async () => {});
  }

  /** Fails, and stays as it was, if it cannot be remembered. */
  async setInterval(minutes: number): Promise<void> {
    const before = this.interval;
    this.interval = minutes;
    try {
      await this.#parts.api.setSetting('pec_interval', String(minutes));
    } catch (error) {
      this.interval = before;
      throw error;
    }
  }

  /** As without mailboxes. */
  forget(): void {
    this.#forgetAnswers();
    this.#changes++;
    this.#set(false);
    this.closeNotice();
    this.mailboxes = [];
    this.problems = [];
    this.skipped = [];
    this.interval = DEFAULT_INTERVAL;
  }
}
