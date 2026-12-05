using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Newsroom;

/// <summary>Ties a child process to this one, so a crash can't leave a model in memory.</summary>
static class ProcessLeash
{
    [StructLayout(LayoutKind.Sequential)]
    struct Limits
    {
        public long ProcessTime;
        public long JobTime;
        public uint Flags;
        public nuint MinWorkingSet;
        public nuint MaxWorkingSet;
        public uint ActiveProcesses;
        public nuint Affinity;
        public uint Priority;
        public uint Scheduling;
        public ulong Io0, Io1, Io2, Io3, Io4, Io5;
        public nuint ProcessMemory;
        public nuint JobMemory;
        public nuint PeakProcess;
        public nuint PeakJob;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern nint CreateJobObjectW(nint security, string? name);

    [DllImport("kernel32.dll")]
    static extern bool SetInformationJobObject(nint job, int kind, ref Limits info, int size);

    [DllImport("kernel32.dll")]
    static extern bool AssignProcessToJobObject(nint job, nint process);

    const uint KillOnClose = 0x2000;
    const int ExtendedLimits = 9;

    // Deliberately never closed: Windows closes it when this process ends, however it ends.
    static readonly nint job = Create();

    static nint Create()
    {
        if (!OperatingSystem.IsWindows())
            return 0;
        var handle = CreateJobObjectW(0, null);
        var limits = new Limits { Flags = KillOnClose };
        return SetInformationJobObject(handle, ExtendedLimits, ref limits, Marshal.SizeOf<Limits>())
            ? handle
            : 0;
    }

    public static void Attach(Process process)
    {
        if (job != 0)
            AssignProcessToJobObject(job, process.Handle);
    }
}
