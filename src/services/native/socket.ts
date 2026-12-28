import koffi from 'koffi';

/**
 * Sockets between programs on the same Linux computer, as the system itself has
 * them. Node's own cannot hand over open files, which is how Wayland passes
 * pictures and keyboards, and they only answer later instead of right away.
 */
type Ptr = bigint;

let known: ReturnType<typeof load> | undefined;
export const libc = (): ReturnType<typeof load> => (known ??= load());

function load() {
  const c = koffi.load('libc.so.6');
  return {
    socket: c.func('int socket(int domain, int type, int protocol)'),
    connect: c.func('int connect(int fd, const uint8 *address, uint length)'),
    bind: c.func('int bind(int fd, const uint8 *address, uint length)'),
    listen: c.func('int listen(int fd, int waiting)'),
    accept: c.func('int accept(int fd, void *address, void *length)'),
    sendmsg: c.func('int64 sendmsg(int fd, void *message, int flags)'),
    recvmsg: c.func('int64 recvmsg(int fd, void *message, int flags)'),
    close: c.func('int close(int fd)'),
    poll: c.func('int poll(_Inout_ uint8 *fds, ulong n, int ms)'),
    calloc: c.func('void *calloc(size_t n, size_t size)'),
    free: c.func('void free(void *p)'),
    into: c.func('void *memcpy(void *to, const uint8 *from, size_t n)'),
    outOf: c.func('void *memcpy(_Out_ uint8 *to, void *from, size_t n)'),
    memfd: c.func('int memfd_create(const char *name, uint flags)'),
    ftruncate: c.func('int ftruncate(int fd, int64 length)'),
    mmap: c.func('void *mmap(void *at, size_t length, int prot, int flags, int fd, int64 offset)'),
    munmap: c.func('int munmap(void *at, size_t length)'),
    getsockopt: c.func('int getsockopt(int fd, int level, int name, _Out_ uint8 *value, _Inout_ uint *length)'),
  };
}

const AF_UNIX = 1, STREAM = 1, CLOEXEC = 0x80000, SOL_SOCKET = 1, RIGHTS = 1, PEERCRED = 17;
const DONTWAIT = 0x40, NOSIGNAL = 0x4000, CMSG_CLOEXEC = 0x40000000;
const ROOM = 1 << 16, FDS = 28;

const address = (path: string): Buffer => {
  const text = Buffer.from(path);
  if (text.length > 107) throw new Error('The path of the socket is too long.');
  const b = Buffer.alloc(110);
  b.writeUInt16LE(AF_UNIX, 0);
  text.copy(b, 2);
  return b;
};

/** Copies bytes from an address of the system into one of ours. */
export function bytesAt(from: Ptr, length: number): Buffer {
  const b = Buffer.allocUnsafeSlow(length);
  if (length) libc().outOf(b, from, length);
  return b;
}

/** One end of a line to another program. */
export class Line {
  readonly fd: number;
  private readonly data: Ptr;
  private readonly control: Ptr;
  private readonly iov: Ptr;
  private readonly head: Ptr;

  constructor(fd: number) {
    const c = libc();
    this.fd = fd;
    this.data = c.calloc(1, ROOM) as Ptr;
    this.control = c.calloc(1, 256) as Ptr;
    this.iov = c.calloc(1, 16) as Ptr;
    this.head = c.calloc(1, 56) as Ptr;
  }

  static to(path: string): Line | null {
    const c = libc(), fd = c.socket(AF_UNIX, STREAM | CLOEXEC, 0) as number;
    if (fd < 0) return null;
    if ((c.connect(fd, address(path), 110) as number) === 0) return new Line(fd);
    c.close(fd);
    return null;
  }

  private message(length: number, control: number): void {
    const c = libc(), iov = Buffer.alloc(16), head = Buffer.alloc(56);
    iov.writeBigUInt64LE(this.data, 0);
    iov.writeBigUInt64LE(BigInt(length), 8);
    c.into(this.iov, iov, 16);
    head.writeBigUInt64LE(this.iov, 16);
    head.writeBigUInt64LE(1n, 24);
    if (control) {
      head.writeBigUInt64LE(this.control, 32);
      head.writeBigUInt64LE(BigInt(control), 40);
    }
    c.into(this.head, head, 56);
  }

  /** Waits until something can be read, at most that long. */
  wait(ms: number, writing = false): boolean {
    const fds = Buffer.alloc(8);
    fds.writeInt32LE(this.fd, 0);
    fds.writeInt16LE(writing ? 4 : 1, 4);
    return (libc().poll(fds, 1, Math.max(0, Math.round(ms))) as number) > 0;
  }

  /** Sends everything, with open files if there are any. */
  send(bytes: Buffer, files: number[] = []): void {
    const c = libc();
    for (let at = 0; at < bytes.length || files.length;) {
      const part = bytes.subarray(at, at + ROOM);
      c.into(this.data, part, part.length);
      let control = 0;
      if (files.length) {
        const m = Buffer.alloc(16 + ((files.length * 4 + 7) & ~7));
        m.writeBigUInt64LE(BigInt(16 + files.length * 4), 0);
        m.writeInt32LE(SOL_SOCKET, 8);
        m.writeInt32LE(RIGHTS, 12);
        files.forEach((f, i) => m.writeInt32LE(f, 16 + i * 4));
        c.into(this.control, m, m.length);
        control = m.length;
      }
      this.message(part.length, control);
      const n = Number(c.sendmsg(this.fd, this.head, DONTWAIT | NOSIGNAL));
      if (n < 0) {
        // Full. The other side needs a moment.
        if (!this.wait(2000, true)) throw new Error('The other program does not listen anymore.');
        continue;
      }
      at += n;
      files = [];
    }
  }

  /** What has come in. Null when there is nothing, and an empty one when the other side has hung up. */
  receive(): { bytes: Buffer; files: number[] } | null {
    const c = libc();
    const take = (): number => { this.message(ROOM, 256); return Number(c.recvmsg(this.fd, this.head, DONTWAIT | CMSG_CLOEXEC)); };
    let n = take();
    if (n < 0) {
      if (!this.wait(0)) return null;
      // Something came just now, or the line is broken. A second try tells which.
      n = take();
      if (n < 0) return { bytes: Buffer.alloc(0), files: [] };
    }
    const files: number[] = [], length = Number(bytesAt(this.head, 56).readBigUInt64LE(40)), control = bytesAt(this.control, Math.min(256, length));
    for (let at = 0; at + 16 <= control.length;) {
      const size = Number(control.readBigUInt64LE(at));
      if (size < 16) break;
      if (control.readInt32LE(at + 8) === SOL_SOCKET && control.readInt32LE(at + 12) === RIGHTS) {
        for (let i = 16; i + 4 <= size && files.length < FDS; i += 4) files.push(control.readInt32LE(at + i));
      }
      at += (size + 7) & ~7;
    }
    return { bytes: bytesAt(this.data, n), files };
  }

  /** The process at the other end, as the system knows it. */
  peer(): { pid: number; uid: number } {
    const b = Buffer.alloc(12), n = [12];
    if (libc().getsockopt(this.fd, SOL_SOCKET, PEERCRED, b, n) !== 0) return { pid: 0, uid: -1 };
    return { pid: b.readInt32LE(0), uid: b.readInt32LE(4) };
  }

  close(): void {
    const c = libc();
    c.close(this.fd);
  }
}

/** Waits for programs that call at this path. */
export function listenAt(path: string): { accept(): Line | null; close(): void } {
  const c = libc(), fd = c.socket(AF_UNIX, STREAM | CLOEXEC | 0x800 /* do not wait */, 0) as number;
  if (fd < 0 || c.bind(fd, address(path), 110) !== 0 || c.listen(fd, 4) !== 0) throw new Error('No line to the part that looks at the screen could be opened.');
  return {
    accept() {
      const got = c.accept(fd, null, null) as number;
      return got < 0 ? null : new Line(got);
    },
    close: () => void c.close(fd),
  };
}

/** Memory that another program may be given to look into. */
export function shared(length: number, readable = false): { fd: number; at: Ptr; length: number; free(): void } {
  const c = libc(), fd = c.memfd('glyphs', 1 /* not for programs it starts */) as number;
  if (fd < 0 || c.ftruncate(fd, length) !== 0) throw new Error('There is no memory for a picture of the screen.');
  const at = c.mmap(null, length, readable ? 1 : 3, 1 /* shared */, fd, 0) as Ptr;
  if (BigInt.asIntN(64, at ?? -1n) === -1n) throw new Error('There is no memory for a picture of the screen.');
  return { fd, at, length, free: () => { c.munmap(at, length); c.close(fd); } };
}
