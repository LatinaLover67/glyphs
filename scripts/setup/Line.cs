using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Windows.Threading;

/// <summary>
/// The line to the Glyphs that was just installed. Connecting Claude and getting
/// the voice is done by the app itself (src/main/setup.ts); this window only shows
/// how it goes and passes on what the user chooses. Only programs of this user can
/// open the line, and its name is new each time.
/// </summary>
sealed class Line
{
    readonly string name = "Glyphs.Setup." + Guid.NewGuid().ToString("N");
    readonly List<string> waiting = new List<string>();
    NamedPipeServerStream pipe;
    StreamWriter to;
    volatile bool over;
    public Action<string[]> Heard = delegate { };
    public Action Lost = delegate { };

    /// <summary>Starts Glyphs, which then calls back.</summary>
    public void Open(string exe, string args, string folder)
    {
        Dispatcher ui = Dispatcher.CurrentDispatcher;
        PipeSecurity mine = new PipeSecurity();
        mine.AddAccessRule(new PipeAccessRule(WindowsIdentity.GetCurrent().User, PipeAccessRights.FullControl, AccessControlType.Allow));
        pipe = new NamedPipeServerStream(name, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous, 4096, 4096, mine);
        new Thread(delegate()
        {
            try
            {
                Process.Start(new ProcessStartInfo(exe, (args + " --hidden --setup=" + name).Trim()) { UseShellExecute = true, WorkingDirectory = folder });
                IAsyncResult call = pipe.BeginWaitForConnection(null, null);
                if (!call.AsyncWaitHandle.WaitOne(45000)) throw new TimeoutException();
                pipe.EndWaitForConnection(call);
                lock (waiting)
                {
                    to = new StreamWriter(pipe, new UTF8Encoding(false)) { AutoFlush = true, NewLine = "\n" };
                    foreach (string l in waiting) to.WriteLine(l);
                    waiting.Clear();
                }
                StreamReader from = new StreamReader(pipe, new UTF8Encoding(false));
                for (string l; (l = from.ReadLine()) != null; ) { string[] parts = l.Split('\t'); ui.BeginInvoke(new Action(delegate { if (!over) Heard(parts); })); }
            }
            catch (Exception) { /* It is gone, or never came. */ }
            ui.BeginInvoke(new Action(delegate { if (!over) { Close(); Lost(); } }));
        }) { IsBackground = true }.Start();
    }

    /// <summary>What is said before Glyphs is there reaches it as soon as it is.</summary>
    public void Say(string text)
    {
        lock (waiting)
        {
            if (to == null) { waiting.Add(text); return; }
            try { to.WriteLine(text); } catch (Exception) { /* Lost follows. */ }
        }
    }

    public void Close()
    {
        over = true;
        try { pipe.Dispose(); } catch (Exception) { }
    }
}
