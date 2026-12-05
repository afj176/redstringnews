using System.Globalization;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>Load is a percentage. Null means Windows gives no reading.</summary>
public sealed record AdapterReading(
    double? Load,
    long? Dedicated,
    long? Shared,
    double? Temperature = null,
    double? Watts = null,
    double? WattLimit = null
);

public sealed record Reading(
    double? Cpu,
    long RamUsed,
    long RamTotal,
    Dictionary<long, AdapterReading> Adapters,
    Dictionary<string, AdapterReading[]> Nvidia
);

/// <summary>Live usage from the performance counters Task Manager reads.</summary>
[SupportedOSPlatform("windows")]
public sealed unsafe partial class Sensors : IDisposable
{
    [DllImport("pdh.dll")]
    static extern int PdhOpenQueryW(nint source, nint user, out nint query);

    [DllImport("pdh.dll", CharSet = CharSet.Unicode)]
    static extern int PdhAddEnglishCounterW(nint query, string path, nint user, out nint counter);

    [DllImport("pdh.dll")]
    static extern int PdhCollectQueryData(nint query);

    [DllImport("pdh.dll")]
    static extern int PdhGetFormattedCounterArrayW(
        nint counter,
        uint format,
        ref int size,
        out int count,
        byte* items
    );

    [DllImport("pdh.dll")]
    static extern int PdhCloseQuery(nint query);

    [StructLayout(LayoutKind.Sequential)]
    struct MemoryStatus
    {
        public uint Length;
        public uint Load;
        public ulong Total,
            Free,
            TotalPage,
            FreePage,
            TotalVirtual,
            FreeVirtual,
            Extended;
    }

    [DllImport("kernel32.dll")]
    static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);

    [GeneratedRegex(@"luid_0x([0-9a-f]+)_0x([0-9a-f]+)_phys_\d+(?:_eng_(\d+))?", RegexOptions.IgnoreCase)]
    private static partial Regex Instance();

    readonly Lock gate = new();
    readonly nint query;
    readonly nint cpu,
        engines,
        dedicated,
        shared;
    bool closed;

    public Sensors()
    {
        if (PdhOpenQueryW(0, 0, out query) != 0)
        {
            closed = true;
            return;
        }
        nint Add(string path) => PdhAddEnglishCounterW(query, path, 0, out var c) == 0 ? c : 0;
        cpu = Add(@"\Processor Information(_Total)\% Processor Utility");
        if (cpu == 0)
            cpu = Add(@"\Processor(_Total)\% Processor Time");
        engines = Add(@"\GPU Engine(*)\Utilization Percentage");
        dedicated = Add(@"\GPU Adapter Memory(*)\Dedicated Usage");
        shared = Add(@"\GPU Adapter Memory(*)\Shared Usage");
        // Rates need two samples, so the first reading after this has something to compare with.
        PdhCollectQueryData(query);
    }

    static List<(string Name, double Value)> Values(nint counter)
    {
        var values = new List<(string, double)>();
        if (counter == 0)
            return values;
        const uint doubles = 0x200,
            uncapped = 0x8000;
        int size = 0;
        PdhGetFormattedCounterArrayW(counter, doubles | uncapped, ref size, out _, null);
        if (size == 0)
            return values;
        var buffer = new byte[size];
        fixed (byte* p = buffer)
        {
            if (PdhGetFormattedCounterArrayW(counter, doubles | uncapped, ref size, out var n, p) != 0)
                return values;
            // Each item is a name pointer, a status and a double.
            for (int i = 0; i < n; i++)
            {
                var item = p + i * 24;
                if (*(uint*)(item + 8) is 0 or 1)
                    values.Add((Marshal.PtrToStringUni(*(nint*)item) ?? "", *(double*)(item + 16)));
            }
        }
        return values;
    }

    static (long Luid, int Engine)? Parse(string name)
    {
        var m = Instance().Match(name);
        if (!m.Success)
            return null;
        uint Part(int i) => uint.Parse(m.Groups[i].ValueSpan, NumberStyles.HexNumber);
        return ((long)Part(1) << 32 | Part(2), m.Groups[3].Success ? int.Parse(m.Groups[3].ValueSpan) : 0);
    }

    static Dictionary<long, long> Memory(nint counter) =>
        Values(counter)
            .Select(v => (Key: Parse(v.Name), v.Value))
            .Where(v => v.Key != null)
            .GroupBy(v => v.Key!.Value.Luid)
            .ToDictionary(g => g.Key, g => (long)g.Sum(v => v.Value));

    public Reading Read()
    {
        lock (gate)
        {
            var status = new MemoryStatus { Length = (uint)sizeof(MemoryStatus) };
            GlobalMemoryStatusEx(ref status);
            var used = (long)(status.Total - status.Free);
            if (closed || PdhCollectQueryData(query) != 0)
                return new(null, used, (long)status.Total, [], Nvml.Read());
            // Processes share an engine, so add them up. A device is as busy as its busiest engine.
            var loads = Values(engines)
                .Select(v => (Key: Parse(v.Name), v.Value))
                .Where(v => v.Key != null)
                .GroupBy(v => v.Key!.Value)
                .GroupBy(g => g.Key.Luid, g => g.Sum(v => v.Value))
                .ToDictionary(g => g.Key, g => Math.Clamp(g.Max(), 0, 100));
            var own = Memory(dedicated);
            var borrowed = Memory(shared);
            var processor = Values(cpu);
            return new(
                processor.Count > 0 ? Math.Clamp(processor[0].Value, 0, 100) : null,
                used,
                (long)status.Total,
                loads
                    .Keys.Union(own.Keys)
                    .Union(borrowed.Keys)
                    .ToDictionary(
                        id => id,
                        id => new AdapterReading(
                            loads.TryGetValue(id, out var l) ? l : null,
                            own.TryGetValue(id, out var d) ? d : null,
                            borrowed.TryGetValue(id, out var s) ? s : null
                        )
                    ),
                Nvml.Read()
            );
        }
    }

    public void Dispose()
    {
        lock (gate)
        {
            if (closed)
                return;
            closed = true;
            PdhCloseQuery(query);
        }
    }
}

/// <summary>
/// NVIDIA's management library. Windows counters miss CUDA work, so NVIDIA cards are read here.
/// It ships with the driver, in System32.
/// </summary>
[SupportedOSPlatform("windows")]
public static unsafe class Nvml
{
    static readonly nint lib = Load();
    static readonly delegate* unmanaged<uint*, int> count;
    static readonly delegate* unmanaged<uint, nint*, int> handle;
    static readonly delegate* unmanaged<nint, byte*, uint, int> name;
    static readonly delegate* unmanaged<nint, uint*, int> utilization;
    static readonly delegate* unmanaged<nint, ulong*, int> memory;
    static readonly delegate* unmanaged<nint, int, uint*, int> temperature;
    static readonly delegate* unmanaged<nint, uint*, int> power;
    static readonly delegate* unmanaged<nint, uint*, int> limit;

    static nint Load()
    {
        if (
            !NativeLibrary.TryLoad(
                "nvml.dll",
                typeof(Nvml).Assembly,
                DllImportSearchPath.System32,
                out var h
            )
        )
            return 0;
        var init = NativeLibrary.TryGetExport(h, "nvmlInit_v2", out var p) ? p : 0;
        return init != 0 && ((delegate* unmanaged<int>)init)() == 0 ? h : 0;
    }

    static nint At(string export) =>
        lib != 0 && NativeLibrary.TryGetExport(lib, export, out var p) ? p : 0;

    static Nvml()
    {
        count = (delegate* unmanaged<uint*, int>)At("nvmlDeviceGetCount_v2");
        handle = (delegate* unmanaged<uint, nint*, int>)At("nvmlDeviceGetHandleByIndex_v2");
        name = (delegate* unmanaged<nint, byte*, uint, int>)At("nvmlDeviceGetName");
        utilization = (delegate* unmanaged<nint, uint*, int>)At("nvmlDeviceGetUtilizationRates");
        memory = (delegate* unmanaged<nint, ulong*, int>)At("nvmlDeviceGetMemoryInfo");
        temperature = (delegate* unmanaged<nint, int, uint*, int>)At("nvmlDeviceGetTemperature");
        power = (delegate* unmanaged<nint, uint*, int>)At("nvmlDeviceGetPowerUsage");
        limit = (delegate* unmanaged<nint, uint*, int>)At("nvmlDeviceGetEnforcedPowerLimit");
    }

    public static bool Supported(string card) => lib != 0 && card.StartsWith("NVIDIA", StringComparison.OrdinalIgnoreCase);

    /// <summary>Readings by card name, in NVIDIA's order for cards that share a name.</summary>
    public static Dictionary<string, AdapterReading[]> Read()
    {
        var cards = new List<(string, AdapterReading)>();
        uint n;
        if (count == null || handle == null || name == null || count(&n) != 0)
            return [];
        var text = stackalloc byte[96];
        var rates = stackalloc uint[2];
        var bytes = stackalloc ulong[3];
        for (uint i = 0; i < n; i++)
        {
            nint device;
            if (handle(i, &device) != 0 || name(device, text, 96) != 0)
                continue;
            uint heat,
                milliwatts,
                cap;
            const int core = 0;
            cards.Add(
                (
                    Marshal.PtrToStringUTF8((nint)text) ?? "",
                    new(
                        utilization != null && utilization(device, rates) == 0 ? rates[0] : null,
                        memory != null && memory(device, bytes) == 0 ? (long)bytes[2] : null,
                        null,
                        temperature != null && temperature(device, core, &heat) == 0 ? heat : null,
                        power != null && power(device, &milliwatts) == 0 ? milliwatts / 1000.0 : null,
                        limit != null && limit(device, &cap) == 0 ? cap / 1000.0 : null
                    )
                )
            );
        }
        return cards.GroupBy(c => c.Item1).ToDictionary(g => g.Key, g => g.Select(c => c.Item2).ToArray());
    }
}
