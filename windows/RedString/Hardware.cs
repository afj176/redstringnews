using Newsroom;

namespace RedString;

enum Fit
{
    Gpu,
    Shared,
    Cpu,
    TooLarge,
}

/// <summary>Whether a model fits this computer.</summary>
static class Hardware
{
    /// <summary>Weights, context cache and working buffers, and the picture reader when it is on.</summary>
    public static long Needed(long bytes, Gguf? info, int context, long projector = 0) =>
        Advisor.Needed(bytes, info, context, projector);

    public static Fit Judge(long needed, string backend)
    {
        var pc = Machine.Current;
        bool gpu = backend != "cpu";
        // Integrated graphics borrow system memory, so it only counts once.
        var limit = pc.Ram * .8 + (gpu && !pc.SharedMemory ? pc.GpuMemory * .9 : 0);
        if (needed > limit)
            return Fit.TooLarge;
        if (!gpu)
            return Fit.Cpu;
        return needed < pc.GpuMemory * .94 ? Fit.Gpu : Fit.Shared;
    }
}
