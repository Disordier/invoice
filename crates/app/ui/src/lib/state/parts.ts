// The parts of the state, each with its own area. They reach each other through
// this object, and only while they work: not while they are being created.

import { PreviewState } from '../preview.svelte';
import type { Api } from '../types';
import { ActionsPart } from './actions.svelte';
import { FiltersPart } from './filters.svelte';
import { Flags } from './flags';
import { LibraryPart } from './library.svelte';
import { ListPart } from './list.svelte';
import { PecPart } from './pec.svelte';
import { Problems } from './problems.svelte';
import { SelectionPart } from './selection.svelte';
import { SettingsPart } from './settings.svelte';

export class Parts {
  readonly api: Api;
  readonly preview: PreviewState;
  readonly problems = new Problems(this);
  readonly library = new LibraryPart(this);
  readonly filters = new FiltersPart(this);
  readonly list = new ListPart(this);
  readonly flags = new Flags(this);
  readonly selection = new SelectionPart(this);
  readonly actions = new ActionsPart(this);
  readonly pec = new PecPart(this);
  readonly settings = new SettingsPart(this);

  constructor(api: Api) {
    this.api = api;
    this.preview = new PreviewState(api);
  }
}
