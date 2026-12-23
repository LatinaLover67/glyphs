using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

/// <summary>
/// The app, packed. All files one after the other, cut into pieces that are
/// packed on their own, so that every processor core can work on another one.
/// Windows brings the packing along (LZMS, "Compression API").
///
/// "GLYPHS01", the length of the list, the list, the pieces.
/// </summary>
sealed class Parcel
{
    public sealed class Item { public string Path, Sha; public long Size, At; }
    sealed class Piece { public long At, From; public int Size, Packed; public string Sha; }

    const string Magic = "GLYPHS01";
    const int PieceSize = 16 << 20;
    const uint Lzms = 5;

    [DllImport("cabinet.dll", SetLastError = true)] static extern bool CreateCompressor(uint algorithm, IntPtr alloc, out IntPtr handle);
    [DllImport("cabinet.dll", SetLastError = true)] static extern bool SetCompressorInformation(IntPtr handle, int what, ref uint value, IntPtr size);
    [DllImport("cabinet.dll", SetLastError = true)] static extern bool Compress(IntPtr handle, byte[] data, IntPtr size, byte[] packed, IntPtr room, out IntPtr used);
    [DllImport("cabinet.dll")] static extern bool CloseCompressor(IntPtr handle);
    [DllImport("cabinet.dll", SetLastError = true)] static extern bool CreateDecompressor(uint algorithm, IntPtr alloc, out IntPtr handle);
    [DllImport("cabinet.dll", SetLastError = true)] static extern bool Decompress(IntPtr handle, byte[] packed, IntPtr size, byte[] data, IntPtr room, out IntPtr used);
    [DllImport("cabinet.dll")] static extern bool CloseDecompressor(IntPtr handle);

    public string Version = "";
    public readonly List<Item> Items = new List<Item>();
    readonly List<Piece> pieces = new List<Piece>();
    readonly Func<Stream> open;
    long body;

    public long Size { get { return Items.Sum(i => i.Size); } }

    static string Sha(byte[] b, int n)
    {
        using (SHA256 sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(b, 0, n)).Replace("-", "");
    }
    static void Fill(Stream s, byte[] b, int n)
    {
        for (int at = 0; at < n;)
        {
            int got = s.Read(b, at, n - at);
            if (got <= 0) throw new InvalidDataException("This file is not complete. Download it again.");
            at += got;
        }
    }
    static Exception Failed() { return new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()); }

    /// <summary>`open` gives a new view of the parcel each time, because several threads read at once.</summary>
    public Parcel(Func<Stream> open)
    {
        this.open = open;
        using (Stream s = open())
        {
            byte[] head = new byte[12];
            Fill(s, head, 12);
            if (Encoding.ASCII.GetString(head, 0, 8) != Magic) throw new InvalidDataException("This file is damaged. Download it again.");
            byte[] list = new byte[BitConverter.ToInt32(head, 8)];
            Fill(s, list, list.Length);
            body = 12 + list.Length;
            long at = 0, from = 0, raw = 0;
            foreach (string line in Encoding.UTF8.GetString(list).Split('\n'))
            {
                string[] f = line.Split('\t');
                if (f[0] == "version") Version = f[1];
                if (f[0] == "file") { Items.Add(new Item { Size = long.Parse(f[1], CultureInfo.InvariantCulture), Path = Safe(f[2]), Sha = f[3], At = at }); at += Items[Items.Count - 1].Size; }
                if (f[0] == "piece") { Piece p = new Piece { Size = int.Parse(f[1], CultureInfo.InvariantCulture), Packed = int.Parse(f[2], CultureInfo.InvariantCulture), Sha = f[3], At = raw, From = from }; pieces.Add(p); raw += p.Size; from += p.Packed; }
            }
        }
    }

    /// <summary>A path that stays inside the folder, or an error.</summary>
    public static string Safe(string path)
    {
        if (path.Length == 0 || Path.IsPathRooted(path) || path.Contains(":") || path.Split('/', '\\').Any(p => p == ".." || p == "." || p.Trim().Length == 0)) throw new InvalidDataException("This file is damaged. Download it again.");
        return path.Replace('/', '\\');
    }

    /// <summary>`report` hears how much is done, 0 to 1. `cancelled` is asked again and again.</summary>
    public void Unpack(string folder, Action<double> report, Func<bool> cancelled)
    {
        foreach (Item i in Items)
        {
            string file = Path.Combine(folder, i.Path);
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            using (FileStream f = new FileStream(file, FileMode.Create)) f.SetLength(i.Size);
        }
        int next = -1;
        long done = 0, size = Math.Max(1, Size);
        Exception broken = null;
        ThreadStart work = delegate
        {
            IntPtr handle = IntPtr.Zero;
            try
            {
                if (!CreateDecompressor(Lzms, IntPtr.Zero, out handle)) throw Failed();
                using (Stream s = open())
                {
                    byte[] raw = new byte[PieceSize];
                    for (int n; broken == null && (n = Interlocked.Increment(ref next)) < pieces.Count;)
                    {
                        if (cancelled()) throw new OperationCanceledException();
                        Piece p = pieces[n];
                        byte[] packed = new byte[p.Packed];
                        s.Position = body + p.From;
                        Fill(s, packed, p.Packed);
                        IntPtr used;
                        if (!Decompress(handle, packed, (IntPtr)p.Packed, raw, (IntPtr)p.Size, out used) || used.ToInt64() != p.Size || Sha(raw, p.Size) != p.Sha) throw new InvalidDataException("This file is damaged. Download it again.");
                        foreach (Item i in Items)
                        {
                            long from = Math.Max(i.At, p.At), to = Math.Min(i.At + i.Size, p.At + p.Size);
                            if (from >= to) continue;
                            using (FileStream f = new FileStream(Path.Combine(folder, i.Path), FileMode.Open, FileAccess.Write, FileShare.ReadWrite))
                            {
                                f.Position = from - i.At;
                                f.Write(raw, (int)(from - p.At), (int)(to - from));
                            }
                            report(Interlocked.Add(ref done, to - from) / (double)size);
                        }
                    }
                }
            }
            catch (Exception e) { Interlocked.CompareExchange(ref broken, e, null); }
            finally { if (handle != IntPtr.Zero) CloseDecompressor(handle); }
        };
        Thread[] all = Enumerable.Range(0, Math.Max(1, Math.Min(6, Environment.ProcessorCount - 1))).Select(_ => new Thread(work) { IsBackground = true }).ToArray();
        foreach (Thread t in all) t.Start();
        foreach (Thread t in all) t.Join();
        if (broken != null) throw broken is OperationCanceledException || broken is InvalidDataException || broken is IOException || broken is UnauthorizedAccessException ? broken : new Exception(broken.Message, broken);
    }

    /// <summary>Which of the files in the folder are missing, or not what they should be.</summary>
    public List<string> Broken(string folder, Action<double> report, Func<bool> cancelled)
    {
        List<string> broken = new List<string>();
        long done = 0, size = Math.Max(1, Size);
        // The large ones first, so that no thread is left with one at the end.
        System.Threading.Tasks.Parallel.ForEach(Items.OrderByDescending(i => i.Size), new System.Threading.Tasks.ParallelOptions { MaxDegreeOfParallelism = Math.Max(1, Math.Min(6, Environment.ProcessorCount - 1)) }, delegate(Item i)
        {
            bool fine = false;
            try
            {
                using (FileStream f = new FileStream(Path.Combine(folder, i.Path), FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, 1 << 20))
                using (SHA256 sha = new SHA256CryptoServiceProvider())
                {
                    if (f.Length == i.Size)
                    {
                        byte[] b = new byte[1 << 20];
                        for (int n; !cancelled() && (n = f.Read(b, 0, b.Length)) > 0;) { sha.TransformBlock(b, 0, n, null, 0); report(Interlocked.Add(ref done, n) / (double)size); }
                        sha.TransformFinalBlock(b, 0, 0);
                        fine = BitConverter.ToString(sha.Hash).Replace("-", "") == i.Sha;
                    }
                }
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            if (!fine) lock (broken) broken.Add(i.Path);
        });
        if (cancelled()) throw new OperationCanceledException();
        return broken;
    }

    /// <summary>Packs a folder. Only used while the installer is being built.</summary>
    public static void Pack(string folder, string version, string to)
    {
        folder = Path.GetFullPath(folder).TrimEnd('\\') + "\\";
        string[] files = Directory.GetFiles(folder, "*", SearchOption.AllDirectories).OrderBy(f => Path.GetExtension(f), StringComparer.Ordinal).ThenBy(f => f, StringComparer.Ordinal).ToArray();
        StringBuilder list = new StringBuilder("version\t" + version);
        List<byte[]> raws = new List<byte[]>();
        MemoryStream now = new MemoryStream(PieceSize);
        foreach (string f in files)
        {
            byte[] b = File.ReadAllBytes(f);
            list.Append("\nfile\t" + b.Length + "\t" + f.Substring(folder.Length).Replace('\\', '/') + "\t" + Sha(b, b.Length));
            for (int at = 0; at < b.Length;)
            {
                int n = (int)Math.Min(b.Length - at, PieceSize - now.Length);
                now.Write(b, at, n);
                at += n;
                if (now.Length == PieceSize) { raws.Add(now.ToArray()); now.SetLength(0); }
            }
        }
        if (now.Length > 0) raws.Add(now.ToArray());
        byte[][] packed = new byte[raws.Count][];
        System.Threading.Tasks.Parallel.For(0, raws.Count, new System.Threading.Tasks.ParallelOptions { MaxDegreeOfParallelism = Math.Max(1, Environment.ProcessorCount - 2) }, delegate(int i)
        {
            IntPtr h, used;
            uint block = PieceSize;
            if (!CreateCompressor(Lzms, IntPtr.Zero, out h) || !SetCompressorInformation(h, 1 /* block size */, ref block, (IntPtr)4)) throw Failed();
            byte[] room = new byte[raws[i].Length + (1 << 20)];
            if (!Compress(h, raws[i], (IntPtr)raws[i].Length, room, (IntPtr)room.Length, out used)) throw Failed();
            CloseCompressor(h);
            Array.Resize(ref room, (int)used);
            packed[i] = room;
        });
        for (int i = 0; i < packed.Length; i++) list.Append("\npiece\t" + raws[i].Length + "\t" + packed[i].Length + "\t" + Sha(raws[i], raws[i].Length));
        byte[] head = Encoding.UTF8.GetBytes(list.ToString());
        using (FileStream f = new FileStream(to, FileMode.Create))
        {
            f.Write(Encoding.ASCII.GetBytes(Magic), 0, 8);
            f.Write(BitConverter.GetBytes(head.Length), 0, 4);
            f.Write(head, 0, head.Length);
            foreach (byte[] p in packed) f.Write(p, 0, p.Length);
        }
    }
}
