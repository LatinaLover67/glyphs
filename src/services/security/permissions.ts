import { desktopCapturer, shell, systemPreferences } from 'electron';
import koffi from 'koffi';
import { isWayland } from '../native/x11.ts';
import type { PermissionId, PermissionInfo } from '../../shared/ipc.ts';

/**
 * Reports and requests OS permissions. Requests always go through the system's
 * own prompt or settings page; nothing here changes a permission by itself.
 */
const WHY: Record<PermissionId, [string, string]> = {
  screen: ['Screen recording', 'To see your screen while a task is running.'],
  control: ['Accessibility', 'To move the pointer, type, and read button names.'],
  keyboard: ['Input monitoring', 'To notice when you press a key, so you can always interrupt.'],
  microphone: ['Microphone', 'To hear you while you hold the key, and “Hey Glyphs” in the tray.'],
};

const MAC_PANES: Record<PermissionId, string> = {
  screen: 'Privacy_ScreenCapture',
  control: 'Privacy_Accessibility',
  keyboard: 'Privacy_ListenEvent',
  microphone: 'Privacy_Microphone',
};

/** Whether it may notice key presses. `ask` brings up the system's own question, once. */
function listening(ask = false): PermissionInfo['status'] {
  try {
    const cg = koffi.load('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics');
    return cg.func(`bool ${ask ? 'CGRequestListenEventAccess' : 'CGPreflightListenEventAccess'}()`)() ? 'granted' : 'denied';
  } catch {
    return 'unknown';
  }
}

const WAYLAND = 'This session uses Wayland, which lets no app see or control the screen. Log out, choose the session with “X11” or “Xorg” in its name on the sign-in screen, and log in again. Some systems have none. Glyphs can only open things there.';

function media(kind: 'screen' | 'microphone'): PermissionInfo['status'] {
  // Linux has no such list. An app in a box of its own is asked by the box.
  if (process.platform === 'linux') return 'not-needed';
  const s = systemPreferences.getMediaAccessStatus(kind);
  return s === 'granted' ? 'granted' : s === 'denied' || s === 'restricted' ? 'denied' : 'unknown';
}

export function listPermissions(): PermissionInfo[] {
  const mac = process.platform === 'darwin';
  if (process.platform === 'linux' && isWayland()) return [{ id: 'control', title: 'Seeing and controlling the screen', why: WAYLAND, status: 'denied' }];
  const status: Record<PermissionId, PermissionInfo['status']> = {
    screen: mac ? media('screen') : 'not-needed',
    control: mac ? (systemPreferences.isTrustedAccessibilityClient(false) ? 'granted' : 'denied') : 'not-needed',
    keyboard: mac ? listening() : 'not-needed',
    microphone: media('microphone'),
  };
  return (Object.keys(WHY) as PermissionId[]).map((id) => ({ id, title: WHY[id][0], why: WHY[id][1], status: status[id] }));
}

export async function requestPermission(id: PermissionId): Promise<PermissionInfo[]> {
  if (process.platform === 'darwin') {
    if (id === 'microphone' && media('microphone') === 'unknown') await systemPreferences.askForMediaAccess('microphone');
    else if (id === 'control' && !systemPreferences.isTrustedAccessibilityClient(true)) { /* the call itself shows the prompt */ }
    else {
      // Asking for a capture once is what registers the app in the Screen Recording list.
      if (id === 'keyboard' && listening(true) === 'granted') return listPermissions();
      if (id === 'screen') await desktopCapturer.getSources({ types: ['screen'], thumbnailSize: { width: 1, height: 1 } }).catch(() => []);
      await shell.openExternal(`x-apple.systempreferences:com.apple.preference.security?${MAC_PANES[id]}`);
    }
  } else if (process.platform === 'win32' && id === 'microphone') {
    await shell.openExternal('ms-settings:privacy-microphone');
  }
  return listPermissions();
}

/** A short instruction when something essential is missing, or null when ready to act. */
export function missingForControl(): string | null {
  if (process.platform === 'linux' && isWayland()) return WAYLAND;
  if (process.platform !== 'darwin') return null;
  const byId = Object.fromEntries(listPermissions().map((p) => [p.id, p.status]));
  if (byId.screen !== 'granted') return 'Allow screen recording in System Settings, then restart the app.';
  if (byId.control !== 'granted') return 'Allow Accessibility access in System Settings to let the agent use the mouse and keyboard.';
  return null;
}
