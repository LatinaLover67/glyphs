import koffi from 'koffi';

/** D-Bus, the line between programs on Linux, through GLib, which every desktop brings. */
type Ptr = bigint;

export type Value = string | number | boolean | Value[] | null;

/** Text for a message, in the notation of GLib. */
export const quote = (s: string): string => `'${s.replace(/[\\']/g, '\\$&').replace(/[\u0000-\u001f]/g, ' ')}'`;

export interface Bus {
  /** `args` is a tuple in the notation of GLib, such as "('name', 3)". Null when it did not work. */
  call(to: string, path: string, iface: string, method: string, args: string, done: (v: Value) => void, timeoutMs?: number): void;
  /** Asks and waits, at most that long. */
  ask(to: string, path: string, iface: string, method: string, args: string, timeoutMs?: number): Value;
  /** Works off answers until nothing is outstanding, or until then. */
  finish(until: number): void;
  /** Hears signals from now on. */
  hear(iface: string, member: string, on: (sender: string, path: string, v: Value) => void): void;
  /** Handles what has come in, without waiting. */
  poll(): void;
  /** Asks for an open file, which cannot travel as text. */
  file(to: string, path: string, iface: string, method: string, args: string, timeoutMs?: number): number | null;
  /** Offers methods to other programs under the name of this connection. `on` gives the answer in the notation of GLib, or null for nothing. */
  offer(path: string, xml: string, on: (sender: string, method: string, v: Value) => string | null): boolean;
  /** What others call this connection. */
  readonly name: string;
}

let opened: ReturnType<typeof load> | undefined;
/** One for the whole process. */
export const openGlib = (): ReturnType<typeof load> => (opened ??= load());

function load() {
  const gio = koffi.load('libgio-2.0.so.0'), glib = koffi.load('libglib-2.0.so.0');

  const g_bus_get_sync = gio.func('void *g_bus_get_sync(int type, void *cancel, void **error)');
  const g_connect = gio.func('void *g_dbus_connection_new_for_address_sync(const char *address, int flags, void *observer, void *cancel, void **error)');
  const g_call = gio.func('void g_dbus_connection_call(void *c, const char *to, const char *path, const char *iface, const char *method, void *args, void *reply, int flags, int timeout, void *cancel, void *done, void *data)');
  const g_finish = gio.func('void *g_dbus_connection_call_finish(void *c, void *result, _Out_ void **error)');
  const g_subscribe = gio.func('uint g_dbus_connection_signal_subscribe(void *c, const char *sender, const char *iface, const char *member, const char *path, const char *arg0, int flags, void *on, void *data, void *free)');
  const g_error_free = glib.func('void g_error_free(void *error)');
  const g_iterate = glib.func('int g_main_context_iteration(void *context, int block)');
  const g_parse = glib.func('void *g_variant_parse(void *type, const char *text, void *limit, void *end, void **error)');
  const g_context_new = glib.func('void *g_main_context_new()');
  const g_push = glib.func('void g_main_context_push_thread_default(void *context)');
  const g_pop = glib.func('void g_main_context_pop_thread_default(void *context)');
  const g_timeout_new = glib.func('void *g_timeout_source_new(uint ms)');
  const g_source_on = glib.func('void g_source_set_callback(void *source, void *on, void *data, void *free)');
  const g_source_attach = glib.func('uint g_source_attach(void *source, void *context)');
  const g_source_destroy = glib.func('void g_source_destroy(void *source)');
  const g_source_unref = glib.func('void g_source_unref(void *source)');
  const g_name = gio.func('const char *g_dbus_connection_get_unique_name(void *c)');
  const g_call_files = gio.func('void *g_dbus_connection_call_with_unix_fd_list_sync(void *c, const char *to, const char *path, const char *iface, const char *method, void *args, void *reply, int flags, int timeout, void *files, _Out_ void **got, void *cancel, void **error)');
  const g_file_get = gio.func('int g_unix_fd_list_get(void *files, int index, void **error)');
  const g_object_unref = koffi.load('libgobject-2.0.so.0').func('void g_object_unref(void *o)');
  const g_node_new = gio.func('void *g_dbus_node_info_new_for_xml(const char *xml, void **error)');
  const g_register = gio.func('uint g_dbus_connection_register_object(void *c, const char *path, void *info, void *table, void *data, void *free, void **error)');
  const g_answer = gio.func('void g_dbus_method_invocation_return_value(void *invocation, void *value)');
  const g_unref = glib.func('void g_variant_unref(void *v)');
  const g_classify = glib.func('int g_variant_classify(void *v)');
  const g_n = glib.func('size_t g_variant_n_children(void *v)');
  const g_child = glib.func('void *g_variant_get_child_value(void *v, size_t i)');
  const g_string = glib.func('const char *g_variant_get_string(void *v, void *length)');
  const g_int32 = glib.func('int32 g_variant_get_int32(void *v)');
  const g_uint32 = glib.func('uint32 g_variant_get_uint32(void *v)');
  const g_int64 = glib.func('int64 g_variant_get_int64(void *v)');
  const g_uint64 = glib.func('uint64 g_variant_get_uint64(void *v)');
  const g_int16 = glib.func('int16 g_variant_get_int16(void *v)');
  const g_uint16 = glib.func('uint16 g_variant_get_uint16(void *v)');
  const g_byte = glib.func('uint8 g_variant_get_byte(void *v)');
  const g_boolean = glib.func('int g_variant_get_boolean(void *v)');
  const g_double = glib.func('double g_variant_get_double(void *v)');

  function read(v: Ptr): Value {
    switch (String.fromCharCode(g_classify(v) as number)) {
      case 's': case 'o': case 'g': return g_string(v, null) as string;
      case 'b': return Boolean(g_boolean(v));
      case 'i': return g_int32(v) as number;
      case 'u': return g_uint32(v) as number;
      case 'x': return Number(g_int64(v));
      case 't': return Number(g_uint64(v));
      case 'n': return g_int16(v) as number;
      case 'q': return g_uint16(v) as number;
      case 'y': return g_byte(v) as number;
      case 'd': return g_double(v) as number;
      case 'h': return null;
      default: {
        // A list, a tuple, an entry of a dictionary, or a box around one of all these.
        const n = Number(g_n(v)), out: Value[] = [];
        for (let i = 0; i < n; i++) {
          const c = g_child(v, i) as Ptr;
          out.push(read(c));
          g_unref(c);
        }
        return g_classify(v) === 118 /* v */ ? out[0]! : out;
      }
    }
  }

  const OnDone = koffi.proto('void GOnDone(void *source, void *result, void *data)');
  const OnSignal = koffi.proto('void GOnSignal(void *c, const char *sender, const char *path, const char *iface, const char *member, void *args, void *data)');
  const OnCall = koffi.proto('void GOnCall(void *c, const char *sender, const char *path, const char *iface, const char *method, void *args, void *invocation, void *data)');
  const OnTime = koffi.proto('int GOnTime(void *data)');

  /** One of its own. In the main process, Electron works off the one that everybody shares, and must not be interrupted. */
  const context = g_context_new() as Ptr;
  const within = <T>(run: () => T): T => {
    g_push(context);
    try { return run(); } finally { g_pop(context); }
  };

  function wrap(c: Ptr): Bus {
    const waiting = new Map<number, (v: Value) => void>(), names = new Map<number, string>();
    let seq = 0;
    const onDone = koffi.register((_source: Ptr, result: Ptr, data: Ptr | null) => {
      const id = Number(data ?? 0n), done = waiting.get(id);
      waiting.delete(id);
      const name = names.get(id);
      names.delete(id);
      const wrong: [Ptr | null] = [null], v = g_finish(c, result, wrong) as Ptr | null;
      if (wrong[0]) {
        if (process.env.GLYPHS_TRACE) console.error('bus:', name, koffi.decode(wrong[0], 8, 'char *'));
        g_error_free(wrong[0]);
      }
      let value: Value = null;
      if (v) {
        try { value = read(v); } finally { g_unref(v); }
      }
      done?.(value);
    }, koffi.pointer(OnDone));
    let rung = false;
    const onTime = koffi.register(() => { rung = true; return 0; }, koffi.pointer(OnTime));

    const bus: Bus = {
      call(to, path, iface, method, args, done, timeoutMs = 400) {
        const v = args ? (g_parse(null, args, null, null, null) as Ptr | null) : null;
        if (args && !v) return done(null);
        const id = ++seq;
        waiting.set(id, done);
        if (process.env.GLYPHS_TRACE) names.set(id, `${to} ${method}`);
        within(() => g_call(c, to, path, iface, method, v, null, 0, timeoutMs, null, onDone, BigInt(id)));
        if (v) g_unref(v);
      },
      ask(to, path, iface, method, args, timeoutMs = 400) {
        let answer: Value = null, there = false;
        bus.call(to, path, iface, method, args, (v) => { answer = v; there = true; }, timeoutMs);
        while (!there) g_iterate(context, 1);
        return answer;
      },
      finish(until) {
        const left = until - Date.now();
        rung = left <= 0;
        // So that waiting for an answer ends in time even when none comes.
        const timer = g_timeout_new(Math.max(0, left)) as Ptr;
        g_source_on(timer, onTime, null, null);
        g_source_attach(timer, context);
        while (waiting.size && !rung) g_iterate(context, 1);
        // One that is left over would cut the next question short.
        g_source_destroy(timer);
        g_source_unref(timer);
        if (waiting.size) for (const id of [...waiting.keys()]) waiting.set(id, () => {});
      },
      hear(iface, member, on) {
        const heard = koffi.register((_c: Ptr, sender: string, path: string, _i: string, _m: string, args: Ptr) => on(sender, path, args ? read(args) : null), koffi.pointer(OnSignal));
        within(() => g_subscribe(c, null, iface, member, null, null, 0, heard, null, null));
      },
      poll() {
        for (let i = 0; i < 500 && g_iterate(context, 0); i++) { /* one more */ }
      },
      file(to, path, iface, method, args, timeoutMs = 4000) {
        const v = args ? (g_parse(null, args, null, null, null) as Ptr | null) : null, got: [Ptr | null] = [null];
        if (args && !v) return null;
        const answer = g_call_files(c, to, path, iface, method, v, null, 0, timeoutMs, null, got, null, null) as Ptr | null;
        if (v) g_unref(v);
        if (answer) g_unref(answer);
        if (!got[0]) return null;
        const fd = g_file_get(got[0], 0, null) as number;
        g_object_unref(got[0]);
        return fd < 0 ? null : fd;
      },
      offer(path, xml, on) {
        const node = g_node_new(xml, null) as Ptr | null;
        if (!node) return false;
        // The first interface that is described. It stands behind a counter, the path and the list of them.
        const info = koffi.decode(koffi.decode(node, 16, 'void *'), 'void *') as Ptr;
        const called = koffi.register((_c: Ptr, sender: string, _p: string, _i: string, method: string, args: Ptr | null, invocation: Ptr) => {
          let text: string | null = null;
          try { text = on(sender, method, args ? read(args) : null); } catch { /* it gets nothing */ }
          // Whoever asked has to get an answer, and this gives up our hold on the question.
          g_answer(invocation, text ? (g_parse(null, text, null, null, null) as Ptr | null) : null);
        }, koffi.pointer(OnCall));
        // The table with what to do for a method, and room for eight more things that it may be asked for one day.
        const table = koffi.alloc('void *', 12);
        koffi.encode(table, koffi.array('void *', 12), [called, ...Array<null>(11).fill(null)]);
        return within(() => g_register(c, path, info, table, null, null, null) as number) !== 0;
      },
      name: g_name(c) as string,
    };
    return bus;
  }

  return {
    session(): Bus | null {
      const c = g_bus_get_sync(2 /* session */, null, null) as Ptr | null;
      return c ? wrap(c) : null;
    },
    at(address: string): Bus | null {
      const c = g_connect(address, 1 | 8 /* as a client of a bus */, null, null, null) as Ptr | null;
      return c ? wrap(c) : null;
    },
  };
}
