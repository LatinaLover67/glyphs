import { isCoarse } from '../capture/view.ts';
import { OWN } from '../capture/hidden.ts';
import type { Observation } from './ports.ts';

const MOST_NAMES = 60;

/** Claude works from the picture, so this is only what the picture cannot show. */
export function describe(o: Observation, note = '', before = 0): string {
  // Small print is easily misread in a picture that had to be shrunk.
  const names = isCoarse(o.view, o.image) ? [...new Set([...o.elements.values()].filter((e) => e.enabled && e.name && e.name.length <= 40).map((e) => e.name))] : [];
  const hidden = o.hidden.filter((h) => h !== OWN);
  return [
    before ? `The first ${before === 1 ? 'picture was' : `${before} pictures were`} taken on the way, one at each look, in that order. The last one is the screen as it is now, and only that one counts for x and y.` : '',
    // Only this one: a list of all windows made it wander.
    o.front?.title ? `The window in front is "${o.front.title.slice(0, 80)}".` : o.front ? '' : 'No window is in front.',
    names.length ? `Names of the controls in the front window: ${names.slice(0, MOST_NAMES).join(', ')}.` : '',
    note,
    hidden.length ? `Blacked out because the user marked it private: ${hidden.join(', ')}.` : '',
    o.hidden.includes(OWN) ? 'The black box without anything in it is your own panel. If what you need may be behind it, call look: that image comes without it.' : '',
    o.front?.protected ? 'The front window runs as administrator and does not accept input from you. End the task and tell the user.' : '',
  ].filter(Boolean).join('\n');
}
