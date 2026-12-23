import type { Settings } from '../shared/settings.ts';

/** Whether things may move. The user's choice in Settings wins over the system's. */
const reduce = matchMedia('(prefers-reduced-motion: reduce)');
const root = document.documentElement.classList;
let choice: Settings['motion'] = 'on';

const apply = (): void => void root.toggle('still', choice === 'off' || (choice === 'system' && reduce.matches));
reduce.addEventListener('change', apply);

export function setMotion(motion: Settings['motion']): void {
  choice = motion;
  apply();
}

export const still = (): boolean => root.contains('still');
