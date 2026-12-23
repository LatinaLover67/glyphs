/**
 * Offers a worker window's methods to the main process. Browser errors such as
 * DOMException lose their message on the way out of the page, so they are
 * turned into plain errors first.
 */
export function serve<T extends object>(calls: T): void {
  const safe = Object.fromEntries(Object.entries(calls).map(([name, fn]) => [name, async (...args: never[]) => {
    try {
      return await (fn as (...a: never[]) => Promise<unknown>)(...args);
    } catch (err) {
      const e = err as { name?: string; message?: string };
      throw new Error(e?.name && e.name !== 'Error' ? `${e.name}: ${e.message}` : (e?.message ?? String(err)));
    }
  }]));
  window.worker.serve(safe);
}
