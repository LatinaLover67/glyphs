/**
 * Keys that can be held to talk, by the name browsers give them. Only keys that
 * do nothing by themselves or little: a letter would be typed into whatever is in front.
 */
export const TALK_KEY = /^(ControlRight|AltRight|F([1-9]|1\d|2[0-4])|Insert|Pause|ScrollLock)$/;

/** The one used until the user chooses another. Many Macs have no right Ctrl key. */
export const talkKey = (chosen: string, mac: boolean): string => chosen || (mac ? 'AltRight' : 'ControlRight');

export function talkKeyName(code: string, mac: boolean): string {
  const names: Record<string, string> = { ControlRight: 'Right Ctrl', AltRight: mac ? 'Right Option' : 'Right Alt', ScrollLock: 'Scroll Lock' };
  return names[code] ?? code;
}
