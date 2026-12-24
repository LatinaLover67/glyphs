/** One control as reported by the OS accessibility API, in native coordinates. */
export interface UiElement {
  role: string;
  name: string;
  value?: string;
  /** On, chosen or open, as far as it says so. Only known for a single control that was asked about. */
  state?: string;
  /** The control this belongs to, when it is only a word or picture on one. Known under the same condition. */
  within?: UiElement;
  bounds: { x: number; y: number; width: number; height: number };
  enabled: boolean;
  focused: boolean;
  /** Password field. The agent must never type here. */
  secret: boolean;
}

export interface UiSnapshot {
  elements: UiElement[];
  /** True when the element or time budget ran out before the tree did. */
  truncated: boolean;
}

export interface UiTreeReader {
  /** Reads interactive, on-screen controls of one top-level window. */
  read(window: { id: string; pid: number }, limit: number): UiSnapshot;
  /** The control that currently has keyboard focus, if the OS will say. */
  focused(): UiElement | null;
  /** The control under a point right now, for checking an action just before it happens. */
  at(x: number, y: number): UiElement | null;
}
