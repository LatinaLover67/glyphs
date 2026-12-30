import koffi from 'koffi';
import type { UiElement, UiSnapshot, UiTreeReader } from './types.ts';
import { loadCoreFoundation, type Ref } from '../native/core-foundation.ts';

/** macOS Accessibility API (AXUIElement). Needs the Accessibility permission. */

const ROLES: Record<string, string> = {
  AXButton: 'button', AXCheckBox: 'checkbox', AXComboBox: 'combobox', AXPopUpButton: 'combobox', AXTextField: 'textbox',
  AXTextArea: 'textbox', AXSearchField: 'textbox', AXLink: 'link', AXMenuItem: 'menuitem', AXMenuBarItem: 'menuitem',
  AXMenuButton: 'button', AXRadioButton: 'radio', AXSlider: 'slider', AXIncrementor: 'spinner', AXTab: 'tab',
  AXCell: 'dataitem', AXRow: 'listitem', AXDisclosureTriangle: 'button', AXWebArea: 'document',
};
/** The name of these is often only written on them. */
const LABELLED = /^(button|listitem|treeitem|dataitem|link|tab|menuitem)$/;

/** Asked for in one message. Each message costs a round trip to the app. */
const ASKED = ['AXRole', 'AXSubrole', 'AXTitle', 'AXDescription', 'AXPlaceholderValue', 'AXValue', 'AXEnabled', 'AXFocused', 'AXPosition', 'AXSize', 'AXSelected', 'AXExpanded', 'AXVisibleChildren', 'AXChildren'] as const;
type Asked = Record<(typeof ASKED)[number], Ref | null>;

export function createAxReader(): UiTreeReader {
  const cf = loadCoreFoundation();
  const ax = koffi.load('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices');
  const system = koffi.load('/usr/lib/libSystem.B.dylib');

  const AXUIElementCreateApplication = ax.func('void *AXUIElementCreateApplication(int32 pid)');
  const AXUIElementCreateSystemWide = ax.func('void *AXUIElementCreateSystemWide()');
  const AXUIElementSetMessagingTimeout = ax.func('int32 AXUIElementSetMessagingTimeout(void *el, float seconds)');
  const AXUIElementCopyAttributeValue = ax.func('int32 AXUIElementCopyAttributeValue(void *el, void *attr, _Out_ void **v)');
  const AXUIElementCopyMultipleAttributeValues = ax.func('int32 AXUIElementCopyMultipleAttributeValues(void *el, void *attrs, uint32 options, _Out_ void **values)');
  const AXUIElementSetAttributeValue = ax.func('int32 AXUIElementSetAttributeValue(void *el, void *attr, void *v)');
  const AXUIElementCopyElementAtPosition = ax.func('int32 AXUIElementCopyElementAtPosition(void *app, float x, float y, _Out_ void **el)');
  const AXValueGetValue = ax.func('bool AXValueGetValue(void *v, uint32 type, _Out_ double *out)');
  const CFArrayCreate = cf.lib.func('void *CFArrayCreate(void *alloc, void **values, int64 n, void *callbacks)');
  const proc_pidpath = system.func('int proc_pidpath(int pid, _Out_ uint8 *buf, uint32 size)');

  // The names live as long as the process, so the list does not have to hold on to them.
  const names = CFArrayCreate(null, ASKED.map((n) => cf.str(n)), ASKED.length, null) as Ref;

  function attr(el: Ref, name: string): Ref | null {
    const out: [Ref | null] = [null];
    return AXUIElementCopyAttributeValue(el, cf.str(name), out) === 0 ? out[0] : null;
  }

  /** Everything about a control. What it does not have comes as something of another type, which reads as nothing. */
  function ask<T>(el: Ref, use: (a: Asked) => T): T | null {
    const out: [Ref | null] = [null];
    if (AXUIElementCopyMultipleAttributeValues(el, names, 0, out) !== 0 || !out[0]) return null;
    try {
      const values = cf.array(out[0]);
      return use(Object.fromEntries(ASKED.map((n, i) => [n, values[i] ?? null])) as Asked);
    } finally {
      cf.release(out[0]);
    }
  }
  const line = (v: Ref | null): string => cf.text(v).replace(/\s+/g, ' ').trim().slice(0, 120);
  function pair(v: Ref | null, type: number): [number, number] {
    const out = new Float64Array(2);
    if (v) AXValueGetValue(v, type, out);
    return [out[0]!, out[1]!];
  }

  function toElement(a: Asked): UiElement {
    const [x, y] = pair(a.AXPosition, 1 /* CGPoint */), [width, height] = pair(a.AXSize, 2 /* CGSize */);
    const sub = cf.text(a.AXSubrole), secret = sub === 'AXSecureTextField';
    return {
      role: sub === 'AXOutlineRow' ? 'treeitem' : sub === 'AXTabButton' ? 'tab' : ROLES[cf.text(a.AXRole)] ?? 'other',
      name: line(a.AXTitle) || line(a.AXDescription) || line(a.AXPlaceholderValue),
      value: secret ? undefined : line(a.AXValue) || undefined,
      bounds: { x, y, width, height },
      // A large text field does not say whether it can be used, and it can.
      enabled: cf.bool(a.AXEnabled) || !cf.isBool(a.AXEnabled), focused: cf.bool(a.AXFocused), secret,
    };
  }

  /** On, chosen and open, the way the reader for Windows tells it. */
  const stateOf = (a: Asked, role: string): string => [
    /^(checkbox|radio|tab)$/.test(role) ? (cf.isNumber(a.AXValue) ? cf.number(a.AXValue) : Number(cf.bool(a.AXValue))) : '',
    cf.bool(a.AXSelected) ? 1 : 0, cf.bool(a.AXExpanded) ? 1 : 0,
  ].join();

  const childrenOf = (a: Asked): Ref[] => { const seen = cf.array(a.AXVisibleChildren); return seen.length ? seen : cf.array(a.AXChildren); };

  /** The first thing written on a control, a few levels down. */
  function written(a: Asked, depth = 0): string {
    for (const child of childrenOf(a).slice(0, 8)) {
      const found = ask(child, (c) => (cf.text(c.AXRole) === 'AXStaticText' ? line(c.AXValue) || line(c.AXTitle) : '') || (depth < 3 ? written(c, depth + 1) : ''));
      if (found) return found;
    }
    return '';
  }

  /** With its name, its state, and what it belongs to. */
  function whole(el: Ref): UiElement | null {
    const one = (r: Ref): UiElement | null => ask(r, (a) => {
      const e = toElement(a);
      return { ...e, name: e.name || (LABELLED.test(e.role) ? written(a) : ''), state: stateOf(a, e.role) };
    });
    const e = one(el);
    if (!e || e.role !== 'other') return e;
    let at: Ref | null = attr(el, 'AXParent');
    for (let i = 0; at && i < 8; i++) {
      const p = one(at), up: Ref | null = attr(at, 'AXParent');
      cf.release(at);
      if (p && p.role !== 'other') {
        cf.release(up);
        return p.role === 'document' ? e : { ...e, within: p };
      }
      at = up;
    }
    cf.release(at);
    return e;
  }

  /** Browsers and apps made from one only tell what is on their pages once somebody has said that they need it. */
  const woken = new Set<number>();
  function wake(app: Ref, pid: number): void {
    if (woken.has(pid)) return;
    woken.add(pid);
    if (AXUIElementSetAttributeValue(app, cf.str('AXManualAccessibility'), cf.true) === 0) return;
    const path = Buffer.alloc(4096), n = proc_pidpath(pid, path, path.length) as number;
    if (/chrome|chromium|microsoft edge|brave|opera|vivaldi|\/arc\.app/i.test(path.toString('utf8', 0, Math.max(0, n)))) AXUIElementSetAttributeValue(app, cf.str('AXEnhancedUserInterface'), cf.true);
  }

  return {
    read(window, limit): UiSnapshot {
      const app = AXUIElementCreateApplication(window.pid) as Ref;
      AXUIElementSetMessagingTimeout(app, 0.25);
      wake(app, window.pid);
      const root = attr(app, 'AXFocusedWindow') ?? attr(app, 'AXMainWindow');
      const elements: UiElement[] = [];
      const deadline = Date.now() + 700;
      let truncated = false;

      /** Returns the first text it comes across. */
      const walk = (el: Ref, depth: number): string => {
        if (elements.length >= limit || Date.now() > deadline || depth > 40) {
          truncated = true;
          return '';
        }
        return ask(el, (a) => {
          const e = toElement(a), use = e.role !== 'other' && e.bounds.width > 2 && e.bounds.height > 2;
          if (use) elements.push(e);
          let text = cf.text(a.AXRole) === 'AXStaticText' ? line(a.AXValue) || line(a.AXTitle) : '';
          for (const child of childrenOf(a)) {
            const t = walk(child, depth + 1);
            text ||= t;
          }
          if (use && !e.name && LABELLED.test(e.role)) e.name = text;
          return text;
        }) ?? '';
      };

      if (root) walk(root, 0);
      cf.release(root);
      cf.release(app);
      return { elements: elements.filter((e) => e.name || e.value || e.role === 'textbox' || e.role === 'document'), truncated };
    },

    focused(): UiElement | null {
      const all = AXUIElementCreateSystemWide() as Ref;
      AXUIElementSetMessagingTimeout(all, 0.25);
      let el = attr(all, 'AXFocusedUIElement');
      if (!el) {
        const app = attr(all, 'AXFocusedApplication');
        if (app) el = attr(app, 'AXFocusedUIElement');
        cf.release(app);
      }
      cf.release(all);
      const e = el ? whole(el) : null;
      cf.release(el);
      return e;
    },

    at(x, y): UiElement | null {
      const all = AXUIElementCreateSystemWide() as Ref;
      AXUIElementSetMessagingTimeout(all, 0.25);
      const out: [Ref | null] = [null];
      const err = AXUIElementCopyElementAtPosition(all, x, y, out);
      cf.release(all);
      const e = err === 0 && out[0] ? whole(out[0]) : null;
      cf.release(out[0]);
      return e;
    },
  };
}
