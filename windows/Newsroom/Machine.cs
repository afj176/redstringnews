using System.Reflection;
using System.Runtime.InteropServices;

namespace Newsroom;

public sealed record Gpu(string Name, long Memory, bool Integrated);

/// <summary>What this computer can run models on, read from its drivers.</summary>
public sealed record Machine(string Backend, string Api, string Toolkit, Gpu[] Gpus, Gpu[] Unused)
{
    static readonly Lazy<Machine> current = new(Detect);
    public static Machine Current => current.Value;

    public long Ram { get; } = GC.GetGCMemoryInfo().TotalAvailableMemoryBytes;
    public long GpuMemory => Gpus.Sum(g => g.Memory);
    public bool SharedMemory => Gpus.Length > 0 && Gpus.All(g => g.Integrated);
    public string GpuNames =>
        string.Join(
            ", ",
            Gpus.GroupBy(g => g.Name).Select(g => (g.Count() > 1 ? g.Count() + " × " : "") + g.Key)
        );

    public static string Arch =>
        RuntimeInformation.OSArchitecture == Architecture.Arm64 ? "arm64" : "x64";

    static Machine Detect()
    {
        var vulkan = VulkanDevices();
        var seen = vulkan.Select(v => v.Gpu).ToArray();
        if (FromCuda(seen) is { } cuda)
            return cuda;
        // One vendor at a time: a driver cannot pool memory with another vendor's card.
        var chosen =
            vulkan
                .Where(v => !v.Gpu.Integrated)
                .GroupBy(v => v.Vendor)
                .MaxBy(g => g.Sum(v => v.Gpu.Memory))
                ?.ToArray()
            ?? vulkan.OrderByDescending(v => v.Gpu.Memory).Take(1).ToArray();
        if (chosen.Length == 0 || !Runtimes.Exists("vulkan", ""))
            return new("cpu", "", "", [], seen);
        var gpus = chosen.Select(v => v.Gpu).ToArray();
        var api = chosen.Min(v => v.Api);
        return new("vulkan", $"{api >> 22}.{api >> 12 & 0x3ff}", "", gpus, seen.Except(gpus).ToArray());
    }

    // ---- CUDA ----------------------------------------------------------------------

    static nint Load(string library) =>
        NativeLibrary.TryLoad(
            library,
            Assembly.GetExecutingAssembly(),
            DllImportSearchPath.System32,
            out var handle
        )
            ? handle
            : 0;

    static unsafe Machine? FromCuda(Gpu[] seen)
    {
        var lib = Load("nvcuda.dll");
        if (lib == 0)
            return null;
        nint At(string name) => NativeLibrary.TryGetExport(lib, name, out var p) ? p : 0;
        var init = (delegate* unmanaged<uint, int>)At("cuInit");
        var getVersion = (delegate* unmanaged<int*, int>)At("cuDriverGetVersion");
        var getCount = (delegate* unmanaged<int*, int>)At("cuDeviceGetCount");
        var get = (delegate* unmanaged<int*, int, int>)At("cuDeviceGet");
        var getName = (delegate* unmanaged<byte*, int, int, int>)At("cuDeviceGetName");
        var getMemory = (delegate* unmanaged<nuint*, int, int>)At("cuDeviceTotalMem_v2");
        var getAttribute = (delegate* unmanaged<int*, int, int, int>)At("cuDeviceGetAttribute");
        if (
            init == null
            || getVersion == null
            || getCount == null
            || get == null
            || getName == null
            || getMemory == null
            || getAttribute == null
        )
            return null;
        int version,
            count;
        if (init(0) != 0 || getVersion(&version) != 0 || getCount(&count) != 0)
            return null;
        var cards = new List<(Gpu Gpu, int Level)>();
        var buffer = stackalloc byte[256];
        for (int i = 0; i < count; i++)
        {
            int device,
                major,
                minor,
                integrated;
            nuint memory;
            const int capabilityMajor = 75,
                capabilityMinor = 76,
                isIntegrated = 18;
            if (
                get(&device, i) != 0
                || getName(buffer, 256, device) != 0
                || getMemory(&memory, device) != 0
                || getAttribute(&major, capabilityMajor, device) != 0
                || getAttribute(&minor, capabilityMinor, device) != 0
                || getAttribute(&integrated, isIntegrated, device) != 0
            )
                continue;
            var name = Marshal.PtrToStringUTF8((nint)buffer) ?? "";
            cards.Add((new(name, (long)memory, integrated != 0), major * 10 + minor));
        }
        // CUDA 13 dropped cards before compute capability 7.5; CUDA 12 still covers back to 5.0.
        foreach (
            var (toolkit, driver, level) in new[]
            {
                ("13.5", 13000, 75),
                ("12.4", 12040, 50),
            }
        )
        {
            if (version < driver || !Runtimes.Exists("cuda", toolkit))
                continue;
            var usable = cards.Where(c => c.Level >= level).Select(c => c.Gpu).ToArray();
            if (usable.Length == 0)
                continue;
            var names = usable.Select(g => g.Name).ToHashSet();
            return new(
                "cuda",
                $"{version / 1000}.{version % 1000 / 10}",
                toolkit,
                usable,
                seen.Where(g => !names.Contains(g.Name)).ToArray()
            );
        }
        return null;
    }

    // ---- Vulkan --------------------------------------------------------------------

    [StructLayout(LayoutKind.Sequential)]
    unsafe struct ApplicationInfo
    {
        public int Type;
        public void* Next;
        public byte* Name;
        public uint Version;
        public byte* Engine;
        public uint EngineVersion;
        public uint Api;
    }

    [StructLayout(LayoutKind.Sequential)]
    unsafe struct InstanceInfo
    {
        public int Type;
        public void* Next;
        public uint Flags;
        public ApplicationInfo* Application;
        public uint LayerCount;
        public void* Layers;
        public uint ExtensionCount;
        public void* Extensions;
    }

    const uint Vulkan12 = 1u << 22 | 2u << 12;

    static (Gpu Gpu, uint Vendor, uint Api)[] VulkanDevices()
    {
        // Overlays and capture tools hook in as implicit layers. A hardware query does not want them.
        const string layers = "VK_LOADER_LAYERS_DISABLE";
        var previous = Environment.GetEnvironmentVariable(layers);
        Environment.SetEnvironmentVariable(layers, "~implicit~");
        try
        {
            return QueryVulkan();
        }
        finally
        {
            Environment.SetEnvironmentVariable(layers, previous);
        }
    }

    static unsafe (Gpu, uint, uint)[] QueryVulkan()
    {
        var lib = Load("vulkan-1.dll");
        if (lib == 0)
            return [];
        nint At(string name) => NativeLibrary.TryGetExport(lib, name, out var p) ? p : 0;
        var create = (delegate* unmanaged<InstanceInfo*, void*, nint*, int>)At("vkCreateInstance");
        var destroy = (delegate* unmanaged<nint, void*, void>)At("vkDestroyInstance");
        var enumerate = (delegate* unmanaged<nint, uint*, nint*, int>)
            At("vkEnumeratePhysicalDevices");
        var properties = (delegate* unmanaged<nint, byte*, void>)
            At("vkGetPhysicalDeviceProperties");
        var memory = (delegate* unmanaged<nint, byte*, void>)
            At("vkGetPhysicalDeviceMemoryProperties");
        if (
            create == null
            || destroy == null
            || enumerate == null
            || properties == null
            || memory == null
        )
            return [];
        var app = new ApplicationInfo { Api = Vulkan12 };
        var info = new InstanceInfo { Type = 1, Application = &app };
        nint instance;
        if (create(&info, null, &instance) != 0)
            return [];
        try
        {
            uint count;
            if (enumerate(instance, &count, null) != 0 || count == 0)
                return [];
            var handles = new nint[count];
            fixed (nint* p = handles)
                if (enumerate(instance, &count, p) != 0)
                    return [];
            var found = new List<(Gpu, uint, uint)>();
            // VkPhysicalDeviceProperties is 824 bytes; VkPhysicalDeviceMemoryProperties is 520.
            var d = stackalloc byte[2048];
            var m = stackalloc byte[2048];
            foreach (var handle in handles.Take((int)count))
            {
                properties(handle, d);
                var api = *(uint*)d;
                var vendor = *(uint*)(d + 8);
                var kind = *(uint*)(d + 16);
                // 1 integrated, 2 discrete, 3 virtual. The rest are software renderers.
                if (kind is < 1 or > 3 || api < Vulkan12)
                    continue;
                var name = Marshal.PtrToStringUTF8((nint)(d + 20)) ?? "";
                memory(handle, m);
                var heaps = *(uint*)(m + 260);
                long local = 0;
                for (int i = 0; i < heaps; i++)
                {
                    var heap = m + 264 + i * 16;
                    const uint deviceLocal = 1;
                    if ((*(uint*)(heap + 8) & deviceLocal) != 0)
                        local = Math.Max(local, *(long*)heap);
                }
                var gpu = new Gpu(name, local, kind == 1);
                // Two drivers can expose the same integrated chip.
                if (!gpu.Integrated || !found.Any(f => f.Item1.Integrated && f.Item2 == vendor))
                    found.Add((gpu, vendor, api));
            }
            return found.ToArray();
        }
        finally
        {
            destroy(instance, null);
        }
    }
}
