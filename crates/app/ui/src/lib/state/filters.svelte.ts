// The filters, and what there is to choose from.

import { Latest } from '../answers';
import type { Facet, FacetKind, Filter, MonthCount } from '../types';
import type { Parts } from './parts';

/** From the last key to the search. */
const TYPING_MS = 200;

/** The parties to choose from, as supplier or as customer. */
export type Choices = { facets: Facet[]; search: string; chosen?: Facet };

export class FiltersPart {
  /** Changed with `setFilter`, `setText` and `clearFilter` only. */
  filter: Filter = $state.raw({});
  /** The text being typed: it gets into `filter` a little later. */
  text = $state('');
  years: number[] = $state.raw([]);
  /** Those of the year chosen, or of all the years, with their invoices. */
  months: MonthCount[] = $state.raw([]);
  parties: Record<FacetKind, Choices> = $state({
    supplier: { facets: [], search: '' },
    customer: { facets: [], search: '' },
  });

  readonly #parts: Parts;
  readonly #questions = {
    years: new Latest(),
    months: new Latest(),
    supplier: new Latest(),
    customer: new Latest(),
  };
  #typing: ReturnType<typeof setTimeout> | undefined;
  #searching: Partial<Record<FacetKind, ReturnType<typeof setTimeout>>> = {};

  constructor(parts: Parts) {
    this.#parts = parts;
  }

  /** Changes a part of the filter; what is undefined is removed. */
  setFilter(change: Partial<Filter>): void {
    const { list, selection } = this.#parts;
    clearTimeout(this.#typing);
    const next: Filter = { ...this.filter, text: this.text.trim() || undefined, ...change };
    // The months are those of a year.
    if ('year' in change && change.year !== this.filter.year) delete next.month;
    for (const name of Object.keys(next) as (keyof Filter)[]) {
      if (next[name] === undefined) delete next[name];
    }
    const names = new Set([...Object.keys(next), ...Object.keys(this.filter)] as (keyof Filter)[]);
    if ([...names].every((name) => next[name] === this.filter[name])) return;

    if (next.year !== this.filter.year) this.months = [];
    this.filter = next;
    // What is not in view must not be printed or deleted.
    selection.forget();
    list.listing++;
    void list.reload();
  }

  /** The text typed: the list follows when the typing stops. */
  setText(text: string): void {
    this.text = text;
    clearTimeout(this.#typing);
    this.#typing = setTimeout(() => this.setFilter({}), TYPING_MS);
  }

  clearFilter(): void {
    this.text = '';
    const none: Record<keyof Filter, undefined> = {
      year: undefined,
      month: undefined,
      supplierId: undefined,
      customerId: undefined,
      flagged: undefined,
      text: undefined,
    };
    this.setFilter(none);
  }

  chooseParty(kind: FacetKind, facet: Facet | undefined): void {
    this.parties[kind].chosen = facet;
    this.setFilter({ [`${kind}Id`]: facet?.id });
  }

  searchParty(kind: FacetKind, search: string): void {
    const { problems } = this.#parts;
    this.parties[kind].search = search;
    clearTimeout(this.#searching[kind]);
    this.#searching[kind] = setTimeout(
      () => void problems.guard(() => this.loadParties(kind)),
      TYPING_MS,
    );
  }

  async loadParties(kind: FacetKind): Promise<void> {
    const { api } = this.#parts;
    const search = this.parties[kind].search.trim() || undefined;
    const facets = await this.#questions[kind].ask(() => api.facets(kind, this.filter, search));
    if (facets) this.parties[kind].facets = facets;
  }

  async loadYears(): Promise<void> {
    const { api } = this.#parts;
    const years = await this.#questions.years.ask(() => api.years(this.filter));
    if (years) this.years = years;
  }

  async loadMonths(): Promise<void> {
    const { api } = this.#parts;
    const { filter } = this;
    const months = await this.#questions.months.ask(() => api.months(filter));
    if (months) this.months = months;
  }

  /** What the user has typed and chosen. */
  forgetChoices(): void {
    clearTimeout(this.#typing);
    this.text = '';
    this.filter = {};
    this.parties.supplier = { facets: [], search: '' };
    this.parties.customer = { facets: [], search: '' };
  }

  /** The periods go, and no answer on its way is taken. */
  forgetAnswers(): void {
    this.#stopSearching();
    for (const question of Object.values(this.#questions)) void question.ask(async () => {});
    this.years = [];
    this.months = [];
  }

  /** What was typed does not ask for anything any more. */
  stop(): void {
    clearTimeout(this.#typing);
    this.#stopSearching();
  }

  #stopSearching(): void {
    for (const timer of Object.values(this.#searching)) clearTimeout(timer);
  }
}
