import { hyprAsk } from '../../services/input/wayland/shells.ts';

const EFFECTS: [now: string, before: string, value: string][] = [
  ['no_blur', 'noblur', '1'], ['no_shadow', 'noshadow', '1'], ['no_anim', 'noanim', '1'], ['no_dim', 'nodim', '1'], ['border_size', 'bordersize', '0'], ['rounding', 'rounding', '0'],
];
let ask: ReturnType<typeof hyprAsk> | null | undefined;

/**
 * Hyprland blurs what lies behind every window that is see-through, and draws a
 * border and a shadow around it. Behind the window for the drawings that is the
 * whole screen. This switches it off for our own windows and for nothing else,
 * and leaves the settings of the user alone.
 */
export function plainInHypr(pid = process.pid): void {
  const { XDG_RUNTIME_DIR: run, HYPRLAND_INSTANCE_SIGNATURE: which } = process.env;
  if (ask === undefined) ask = process.platform === 'linux' && which ? hyprAsk(`${run}/hypr/${which}/.socket.sock`) : null;
  if (!ask) return;
  try {
    const own = (JSON.parse(ask('j/clients')) as { address: string; pid: number }[]).filter((c) => c.pid === pid && /^0x[0-9a-f]+$/.test(c.address));
    for (const { address } of own) for (const [now, before, value] of EFFECTS) {
      // Newer ones speak Lua, older ones have other names.
      const said = [`dispatch hl.dsp.window.set_prop({ window = "address:${address}", prop = "${now}", value = "${value}" })`, `dispatch setprop address:${address} ${now} ${value}`, `dispatch setprop address:${address} ${before} ${value}`]
        .map((what) => ({ what, answer: ask!(what) })).find(({ answer }) => /^ok/.test(answer));
      if (!said && process.env.GLYPHS_TRACE) console.error('hyprland: does not know', now);
    }
  } catch { /* then it looks as every other window does there */ }
}
