import { initialState, type AppState } from '../shared/state.ts';

/** Single source of truth for the interface. Bursts of updates are sent as one. */
export class Store {
  private value = initialState();
  private timer: NodeJS.Timeout | null = null;
  private readonly publish: (s: AppState) => void;

  constructor(publish: (s: AppState) => void) {
    this.publish = publish;
  }

  get = (): AppState => this.value;

  update = (patch: Partial<AppState>): void => {
    this.value = { ...this.value, ...patch };
    this.timer ??= setTimeout(() => {
      this.timer = null;
      this.publish(this.value);
    }, 24);
  };
}
