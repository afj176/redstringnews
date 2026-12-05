using System.Runtime.InteropServices;
using System.Runtime.Intrinsics.Arm;
using System.Runtime.Intrinsics.X86;
using System.Runtime.Versioning;
using System.Text;
using Microsoft.Win32;

namespace Newsroom;

public enum DeviceKind
{
    Gpu,
    Npu,
}

public sealed record Processor(
    string Name,
    int Performance,
    int Efficient,
    int Threads,
    long Cache,
    string[] Features
)
{
    public int Cores => Performance + Efficient;
}

/// <summary>A GPU or NPU. Luid links it to Windows performance counters; 0 means no readings.</summary>
public sealed record Adapter(
    string Name,
    DeviceKind Kind,
    long Luid,
    long Dedicated,
    long Shared,
    bool Integrated,
    string Driver
);

/// <summary>Every processor, graphics card and neural processor Windows reports.</summary>
[SupportedOSPlatform("windows")]
public static unsafe class Devices
{
    // ---- CPU -----------------------------------------------------------------------

    [DllImport("kernel32.dll")]
    static extern bool GetLogicalProcessorInformationEx(int relation, byte* buffer, ref int length);

    [DllImport("kernel32.dll")]
    static extern bool GetPhysicallyInstalledSystemMemory(out long kilobytes);

    public static long InstalledRam =>
        GetPhysicallyInstalledSystemMemory(out var kb)
            ? kb * 1024
            : GC.GetGCMemoryInfo().TotalAvailableMemoryBytes;

    public static Processor Cpu()
    {
        using var key = Registry.LocalMachine.OpenSubKey(
            @"HARDWARE\DESCRIPTION\System\CentralProcessor\0"
        );
        var name = key?.GetValue("ProcessorNameString")?.ToString()?.Trim() ?? "Unknown processor";
        const int cores = 0,
            caches = 2,
            everything = 0xffff;
        int length = 0;
        GetLogicalProcessorInformationEx(everything, null, ref length);
        var classes = new List<byte>();
        long cache = 0;
        var buffer = new byte[Math.Max(1, length)];
        fixed (byte* start = buffer)
            if (GetLogicalProcessorInformationEx(everything, start, ref length))
                for (var p = start; p < start + length; p += *(int*)(p + 4))
                {
                    if (*(int*)p == cores)
                        classes.Add(p[9]);
                    else if (*(int*)p == caches && p[8] == 3)
                        cache += *(uint*)(p + 12);
                }
        var top = classes.DefaultIfEmpty((byte)0).Max();
        var features = new (string Name, bool Present)[]
        {
            ("SSE4.2", Sse42.IsSupported),
            ("AVX", Avx.IsSupported),
            ("AVX2", Avx2.IsSupported),
            ("FMA", Fma.IsSupported),
            ("AVX-VNNI", AvxVnni.IsSupported),
            ("AVX-512", Avx512F.IsSupported),
            ("NEON", AdvSimd.IsSupported),
            ("Dot product", Dp.IsSupported),
        };
        return new(
            name,
            classes.Count(c => c == top),
            classes.Count(c => c != top),
            Environment.ProcessorCount,
            cache,
            features.Where(f => f.Present).Select(f => f.Name).ToArray()
        );
    }

    // ---- GPUs and NPUs -------------------------------------------------------------

    [DllImport("dxcore.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    static extern int DXCoreCreateAdapterFactory(Guid* id, nint* factory);

    static readonly Guid factoryId = new("78ee5945-c36e-4b13-a669-005dd11c0f06");
    static readonly Guid listId = new("526c7776-40e9-459b-b711-f32ad76dfc28");
    static readonly Guid adapterId = new("f0db4c7f-fe5a-42a2-bd62-f2a6cf6fc83e");
    static readonly Guid graphics11 = new("8c47866b-7583-450d-f0f0-6bada895af4b");
    static readonly Guid graphics12 = new("0c9ece4d-2f6e-4f01-8c96-e89e331b47b1");
    static readonly Guid compute = new("248e2800-a793-4724-abaa-23a6de1be090");
    static readonly Guid machineLearning = new("b71b0d41-1088-422f-a27c-0250b7d3a988");
    static readonly Guid npuType = new("d46140c4-add7-451b-9e56-06fe8c3b58ed");

    /// <summary>Entry in a COM object's method table.</summary>
    static nint Method(nint com, int index) => (*(nint**)com)[index];

    static void Release(nint com) =>
        ((delegate* unmanaged<nint, uint>)Method(com, 2))(com);

    static bool Has(nint adapter, Guid attribute) =>
        ((delegate* unmanaged<nint, Guid*, byte>)Method(adapter, 4))(adapter, &attribute) != 0;

    static byte[] Property(nint adapter, uint id)
    {
        nuint size;
        if (((delegate* unmanaged<nint, uint, nuint*, int>)Method(adapter, 7))(adapter, id, &size) < 0)
            return [];
        var data = new byte[Math.Max(8, (int)size)];
        fixed (byte* p = data)
            return ((delegate* unmanaged<nint, uint, nuint, void*, int>)Method(adapter, 6))(
                adapter,
                id,
                size,
                p
            ) < 0
                ? []
                : data;
    }

    static long Number(nint adapter, uint id) =>
        Property(adapter, id) is { Length: >= 8 } d ? BitConverter.ToInt64(d) : 0;

    static bool Flag(nint adapter, uint id) => Property(adapter, id) is { Length: > 0 } d && d[0] != 0;

    public static Adapter[] Adapters()
    {
        var found = new List<Adapter>();
        try
        {
            Enumerate(found);
        }
        catch (Exception e) when (e is DllNotFoundException or EntryPointNotFoundException) { }
        // A neural processor without a compute driver is still worth showing.
        foreach (var (name, driver) in Accelerators())
        {
            var known = found.FindIndex(a => a.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
            if (known < 0)
                found.Add(new(name, DeviceKind.Npu, 0, 0, 0, true, driver));
            else if (found[known].Driver == "")
                found[known] = found[known] with { Driver = driver };
        }
        return found.OrderBy(a => a.Kind).ThenBy(a => a.Integrated).ThenByDescending(a => a.Dedicated).ToArray();
    }

    static void Enumerate(List<Adapter> found)
    {
        nint factory;
        fixed (Guid* id = &factoryId)
            if (DXCoreCreateAdapterFactory(id, &factory) < 0)
                return;
        try
        {
            // An adapter must support every attribute in a list, so ask about each on its own.
            foreach (var attribute in new[] { graphics11, graphics12, compute, machineLearning, npuType })
            {
                nint list;
                var filter = attribute;
                var wanted = listId;
                if (
                    ((delegate* unmanaged<nint, uint, Guid*, Guid*, nint*, int>)Method(factory, 3))(
                        factory,
                        1,
                        &filter,
                        &wanted,
                        &list
                    ) < 0
                )
                    continue;
                var count = ((delegate* unmanaged<nint, uint>)Method(list, 4))(list);
                for (uint i = 0; i < count; i++)
                {
                    nint adapter;
                    var type = adapterId;
                    if (
                        ((delegate* unmanaged<nint, uint, Guid*, nint*, int>)Method(list, 3))(
                            list,
                            i,
                            &type,
                            &adapter
                        ) < 0
                    )
                        continue;
                    Add(adapter, found);
                    Release(adapter);
                }
                Release(list);
            }
        }
        finally
        {
            Release(factory);
        }
    }

    static void Add(nint adapter, List<Adapter> found)
    {
        const uint luid = 0,
            driver = 1,
            description = 2,
            dedicated = 7,
            shared = 9,
            hardware = 11,
            integrated = 12;
        var id = Number(adapter, luid);
        if (!Flag(adapter, hardware) || found.Any(a => a.Luid == id))
            return;
        var npu = Has(adapter, npuType) || !(Has(adapter, graphics11) || Has(adapter, graphics12));
        var v = Number(adapter, driver);
        found.Add(
            new(
                Encoding.UTF8.GetString(Property(adapter, description)).TrimEnd('\0').Trim(),
                npu ? DeviceKind.Npu : DeviceKind.Gpu,
                id,
                Number(adapter, dedicated),
                Number(adapter, shared),
                Flag(adapter, integrated),
                v == 0 ? "" : $"{v >> 48 & 0xffff}.{v >> 32 & 0xffff}.{v >> 16 & 0xffff}.{v & 0xffff}"
            )
        );
    }

    // ---- Plug and Play -------------------------------------------------------------

    [StructLayout(LayoutKind.Sequential)]
    struct DeviceInfo
    {
        public int Size;
        public Guid Class;
        public uint Instance;
        public nint Reserved;
    }

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)]
    static extern nint SetupDiGetClassDevsW(ref Guid type, string? enumerator, nint parent, uint flags);

    [DllImport("setupapi.dll")]
    static extern bool SetupDiEnumDeviceInfo(nint set, uint index, ref DeviceInfo info);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode)]
    static extern bool SetupDiGetDeviceRegistryPropertyW(
        nint set,
        ref DeviceInfo info,
        uint property,
        nint type,
        byte[] buffer,
        int size,
        nint needed
    );

    [DllImport("setupapi.dll")]
    static extern bool SetupDiDestroyDeviceInfoList(nint set);

    static string Text(nint set, ref DeviceInfo info, uint property)
    {
        var buffer = new byte[1024];
        if (
            !SetupDiGetDeviceRegistryPropertyW(set, ref info, property, 0, buffer, buffer.Length - 2, 0)
        )
            return "";
        var text = Encoding.Unicode.GetString(buffer);
        return text[..text.IndexOf('\0')].Trim();
    }

    static List<(string Name, string Driver)> Accelerators()
    {
        var found = new List<(string, string)>();
        var type = new Guid("f01a9d53-3ff6-48d2-9f97-c8a7004be10c");
        const uint present = 2,
            description = 0,
            driverKey = 9,
            friendlyName = 12;
        var set = SetupDiGetClassDevsW(ref type, null, 0, present);
        if (set == -1)
            return found;
        var info = new DeviceInfo { Size = Marshal.SizeOf<DeviceInfo>() };
        for (uint i = 0; SetupDiEnumDeviceInfo(set, i, ref info); i++)
        {
            var name = Text(set, ref info, friendlyName);
            if (name == "")
                name = Text(set, ref info, description);
            if (name == "")
                continue;
            using var key = Registry.LocalMachine.OpenSubKey(
                @"SYSTEM\CurrentControlSet\Control\Class\" + Text(set, ref info, driverKey)
            );
            found.Add((name, key?.GetValue("DriverVersion")?.ToString() ?? ""));
        }
        SetupDiDestroyDeviceInfoList(set);
        return found;
    }
}
