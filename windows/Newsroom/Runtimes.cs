namespace Newsroom;

public sealed record Package(string Name, long Bytes, string Sha);

/// <summary>Pinned llama.cpp builds by processor, backend and CUDA toolkit.</summary>
public static class Runtimes
{
    public const string Build = "b12716";
    public const string Server = "llama-server.exe";

    static readonly Dictionary<(string Arch, string Backend, string Toolkit), Package[]> all =
        new()
        {
            [("x64", "cpu", "")] =
            [
                new("llama-b12716-bin-win-cpu-x64.zip", 25219691, "3be4f4801c4804abbae1231cfc4aff8bfe8abae21df3f1ca3b4b550057871324"),
            ],
            [("x64", "vulkan", "")] =
            [
                new("llama-b12716-bin-win-vulkan-x64.zip", 39090288, "e4fef2e7d92016ddde6d3df7b0d72bcb62e41656106f3e54eb0fd8abe7b9d653"),
            ],
            [("x64", "cuda", "13.5")] =
            [
                new("llama-b12716-bin-win-cuda-13.5-x64.zip", 226058067, "e6cd4c51ed8c7c37c4f6ce7846279c96b5b9424204627de2e1718505965de446"),
                new("cudart-llama-bin-win-cuda-13.5-x64.zip", 426314199, "c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba"),
            ],
            [("arm64", "cpu", "")] =
            [
                new("llama-b12716-bin-win-cpu-arm64.zip", 13290229, "8f397b4c8c93e82c903cc321bbcacfbc94802d4902f180ca38c5bc41f1850213"),
            ],
            [("arm64", "vulkan", "")] =
            [
                new("llama-b12716-bin-win-vulkan-arm64.zip", 26723077, "ce4e789da9be0be08b102734788507fcb661fb6a329feeb8025fa9536f0cf9b2"),
            ],
            [("arm64", "cuda", "13.5")] =
            [
                new("llama-b12716-bin-win-cuda-13.5-arm64.zip", 213399006, "c3f3032b1c4023d835274f88509200197b5f86509e185f435466f7a2393dadc0"),
                new("cudart-llama-bin-win-cuda-13.5-arm64.zip", 278821062, "f89e7b2457f627d052dd99f42205ddfd01964454809754cdc649cffc74320dca"),
            ],
            [("x64", "cuda", "12.4")] =
            [
                new("llama-b12716-bin-win-cuda-12.4-x64.zip", 358605327, "2bf3a5b7f4862ce0b82ecfe35b3ef1e9b2b0fe6a878c1908dccc73baa0c216bc"),
                new("cudart-llama-bin-win-cuda-12.4-x64.zip", 391443627, "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"),
            ],
        };

    public static bool Exists(string backend, string toolkit) =>
        all.ContainsKey((Machine.Arch, backend, toolkit));

    public static Package[] For(Machine m) =>
        all.TryGetValue((Machine.Arch, m.Backend, m.Toolkit), out var found)
            ? found
            : throw new PlatformNotSupportedException(
                $"llama.cpp has no build for Windows {Machine.Arch}."
            );

    /// <summary>Folder for this machine's runtime. Older CUDA toolkits get their own.</summary>
    public static string Folder(Machine m) =>
        $"{Build}-{m.Backend}" + (m.Toolkit is "" or "13.5" ? "" : "-" + m.Toolkit);
}
