import koffi from 'koffi';
import type { UiElement, UiSnapshot, UiTreeReader } from './types.ts';
import { loadCoreFoundation, type Ref } from '../native/core-foundation.ts';

/** macOS Accessibility API (AXUIElement). Needs the Accessibility permission. */

const ROLES: Record<string, string> = {
  AXButton: 'button', AXCheckBox: 'checkbox', AXComboBox: 'combobox', AXPopUpButton: 'combobox', AXTextField: 'textbox',
  AXTextArea: 'textbox', AXSearchField: 'textbox', AXLink: 'link', AXMenuItem: 'menuitem', AXMenuBarItem: 'menuitem',
  AXMenuButton: 'button', AXRadioButton: 'radio', AXSlider: 'slider', AXIncrementor: 'spinner', AXTab: 'tab',
  AXCell: 'dataitem', AXDisclosureTriangle: 'button', AXWebArea: 'document',
};

export function createAxReader(): UiTreeReader {
  const cf = loadCoreFoundation();
  const ax = koffi.load('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices');

  const AXUIElementCreateApplication = ax.func('void *AXUIElementCreateApplication(int32 pid)');
  const AXUIElementCreateSystemWide = ax.func('void *AXUIElementCreateSystemWide()');
  const AXUIElementSetMessagingTimeout = ax.func('int32 AXUIElementSetMessagingTimeout(void *el, float seconds)');
  const AXUIElementCopyAttributeValue = ax.func('int32 AXUIElementCopyAttributeValue(void *el, void *attr, _Out_ void **v)');
  const AXUIElementCopyElementAtPosition = ax.func('int32 AXUIElementCopyElementAtPosition(void *app, float x, float y, _Out_ void **el)');
  const AXValueGetValue = ax.func('bool AXValueGetValue(void *v, uint32 type, _Out_ double *out)');

  function attr(el: Ref, name: string): Ref | null {
    const out: [Ref | null] = [null];
    return AXUIElementCopyAttributeValue(el, cf.str(name), out) === 0 ? out[0] : null;
  }
  function text(el: Ref, name: string): string {
    const v = attr(el, name);
    const s = cf.text(v);
    cf.release(v);
    return s.replace(/\s+/g, ' ').trim();
  }
  function flag(el: Ref, name: string): boolean {
    const v = attr(el, name);
    const b = cf.bool(v);
    cf.release(v);
    return b;
  }
  function pair(el: Ref, name: string, type: number): [number, number] {
    const v = attr(el, name);
    const out = new Float64Array(2);
    if (v) AXValueGetValue(v, type, out);
    cf.release(v);
    return [out[0]!, out[1]!];
  }

  function toElement(el: Ref, axRole: string): UiElement {
    const [x, y] = pair(el, 'AXPosition', 1 /* CGPoint */);
    const [width, height] = pair(el, 'AXSize', 2 /* CGSize */);
    const secret = text(el, 'AXSubrole') === 'AXSecureTextField';
    const role = ROLES[axRole] ?? 'other';
    return {
      role,
      name: (text(el, 'AXTitle') || text(el, 'AXDescription') || text(el, 'AXPlaceholderValue')).slice(0, 120),
      value: secret ? undefined : text(el, 'AXValue').slice(0, 120) || undefined,
      bounds: { x, y, width, height },
      enabled: flag(el, 'AXEnabled'),
      focused: flag(el, 'AXFocused'),
      secret,
    };
  }

  return {
    read(window, limit): UiSnapshot {
      const app = AXUIElementCreateApplication(window.pid) as Ref;
      AXUIElementSetMessagingTimeout(app, 0.25);
      const root = attr(app, 'AXFocusedWindow') ?? attr(app, 'AXMainWindow');
      const elements: UiElement[] = [];
      const deadline = Date.now() + 700;
      let truncated = false;

      const walk = (el: Ref, depth: number): void => {
        if (elements.length >= limit || Date.now() > deadline || depth > 40) {
          truncated = true;
          return;
        }
        const role = text(el, 'AXRole');
        if (ROLES[role]) {
          const e = toElement(el, role);
          if ((e.name || e.value || e.role === 'textbox') && e.bounds.width > 2 && e.bounds.height > 2) elements.push(e);
        }
        const children = attr(el, 'AXVisibleChildren') ?? attr(el, 'AXChildren');
        for (const child of cf.array(children)) walk(child, depth + 1);
        cf.release(children);
      };

      if (root) walk(root, 0);
      cf.release(root);
      cf.release(app);
      return { elements, truncated };
    },

    focused(): UiElement | null {
      const system = AXUIElementCreateSystemWide() as Ref;
      AXUIElementSetMessagingTimeout(system, 0.25);
      const el = attr(system, 'AXFocusedUIElement');
      cf.release(system);
      if (!el) return null;
      const e = toElement(el, text(el, 'AXRole'));
      cf.release(el);
      return e;
    },

    at(x, y): UiElement | null {
      const system = AXUIElementCreateSystemWide() as Ref;
      AXUIElementSetMessagingTimeout(system, 0.25);
      const out: [Ref | null] = [null];
      const err = AXUIElementCopyElementAtPosition(system, x, y, out);
      cf.release(system);
      const el = out[0];
      if (err !== 0 || !el) return null;
      const e = toElement(el, text(el, 'AXRole'));
      cf.release(el);
      return e;
    },
  };
}
