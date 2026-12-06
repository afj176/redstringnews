// checks.md 3g: model compatibility and updates (updates.md), offline.
// windows/Checks/Program.cs `UpdateChecks()`.
import Foundation
import NewsroomKit

func updateChecks() throws {
    let fx = try Shared.json("fixtures/checks/updates.json")
    func yes(_ all: [Bool]) -> String { all.map { $0 ? "T" : "F" }.joined() }
    func show(_ n: Need?) -> String { n?.description ?? "ok" }
    func strings(_ v: JSONValue?) -> [String] { (v?.array ?? []).map { $0.string ?? "" } }

    // 62.1
    let versions = ["v1.2", "0.16.0-check", " V2 ", "1.2.3+abc", "1.x", "1.2.3.4", "", "1..2"].map { t -> String in
        guard let v = Updates.version(t) else { return "none" }
        return "\(v.major).\(v.minor).\(v.patch)"
    }
    try check(["b12977", "b0012", "v1.1.1", "b", "B12"].map { String(Updates.buildNumber($0)) }.joined(separator: ",") == "12977,12,-1,-1,-1"
              && versions.joined(separator: ",") == "1.2.0,0.16.0,2.0.0,1.2.3,none,none,none,none"
              && yes([Updates.newer("v0.16.0", "0.15.1"), Updates.newer("1.0", "1.0.0"), Updates.newer("x", "1"),
                      Updates.newer("0.15.10", "0.15.9"), Updates.newer("1", "x")]) == "TFFTF",
              "Versions compare by build and by release")

    // 62.2
    let arch = fx["arch"]?.string ?? ""
    let vocab = fx["vocab"]?.string ?? ""
    let s = Support.parse(arch, vocab)
    try check(s != nil
              && s?.architectures.joined(separator: ",") == "(unknown),gemma4,llama,qwen4exp"
              && s?.tokenizers.joined(separator: ",") == "gpt2,llama,no_vocab,none"
              && s?.pretokenizers.joined(separator: ",") == "default,llama-bpe,llama3,qwen2,qwen35"
              && Support.parse(arch, "") == nil
              && Support.parse("", vocab) == nil,
              "Support lists are read from llama.cpp's source")

    // 62.3
    let headers = (fx["headers"]?.array ?? []).map { h -> Header in
        let parts = strings(h)
        return Header(parts.count > 0 ? parts[0] : "", parts.count > 1 ? parts[1] : "", parts.count > 2 ? parts[2] : "")
    }
    let consoles = (fx["console"]?.array ?? []).map { strings($0) }
    try check(headers.count == 9 && consoles.count == 4
              && headers.map { show(Support.check($0, s)) }.joined(separator: " | ")
                == "pre-tokenizer qwen4 | ok | ok | ok | ok | architecture mamba9 | tokenizer plamo9 | ok | ok"
              && Support.check(headers[0], nil) == nil
              && consoles.map { show(Support.fromConsole($0)) }.joined(separator: " | ")
                == "pre-tokenizer qwen4 | architecture mamba9 | tokenizer plamo9 | ok"
              && Support.reason(consoles[0]) == consoles[0][1]
              && Support.reason(consoles[3]) == consoles[3][0]
              && Support.reason([]) == nil,
              "Models that need a newer llama.cpp are told apart")

    // 62.4
    let full = ggufBytes([
        .array([.string("general.architecture"), .string("qwen4exp")]),
        .array([.string("tokenizer.ggml.model"), .string("gpt2")]),
        .array([.string("tokenizer.ggml.pre"), .string("qwen4")]),
    ])
    var bad = full
    bad[0] = UInt8(ascii: "X")
    try check(Gguf.peek(full)?.description == "qwen4exp/gpt2/qwen4"
              && Gguf.peek(Array(full.dropLast(3)))?.description == "qwen4exp/gpt2/"
              && Gguf.peek(Array(full.prefix(40)))?.description == "//"
              && Gguf.peek(Array(full.prefix(23))) == nil
              && Gguf.peek(bad) == nil,
              "A cut-off header still names its tokenizer")

    // 62.5
    let release = fx["release"] ?? .null
    let packages = (fx["pinned"]?.array ?? []).map { Updates.packages(strings($0), "b12716", release) }
    let sums = Updates.sums(fx["sums"]?.string ?? "")
    let listed = packages.map { list -> String in
        guard let list else { return "none" }
        return list.map { "\($0.name):\($0.bytes):\($0.sha.prefix(8))" }.joined(separator: ",")
    }.joined(separator: " | ")
    let sorted = sums.keys.sorted { DotnetText.ordinalLess($0, $1) }.map { "\($0)=\(sums[$0]!.suffix(4))" }.joined(separator: " | ")
    try check(listed == "llama-b12977-bin-win-cuda-13.5-x64.zip:234979953:1d39d900,cudart-llama-bin-win-cuda-13.5-x64.zip:426314199:c2bf4cc2 | none | llama-b12977-bin-ubuntu-x64.tar.gz:23818051:a0a13d30 | none"
              && packages.first??.first?.url == "https://github.com/ggml-org/llama.cpp/releases/download/b12977/llama-b12977-bin-win-cuda-13.5-x64.zip"
              && sorted == "RedStringNews-linux-x86_64.AppImage=1111 | RedStringNews-macos-universal.dmg=0000 | RedStringNews-windows-x64-setup.exe=a3b3"
              && yes([
                  Updates.offered("llama", "b12716", "v1.1.1", "b12977", ""),
                  Updates.offered("llama", "b12977", "v1.1.1", "b12977", ""),
                  Updates.offered("llama", "b12716", "v1.1.1", "b12977", "v1.1.1"),
                  Updates.offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", ""),
                  Updates.offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", "v0.9.8"),
                  Updates.offered("app", "0.15.1", "v0.16.0", "v0.16.0", ""),
                  Updates.offered("app", "0.16.0", "v0.16.0", "v0.16.0", ""),
                  Updates.offered("app", "1.0.0", "v0.16.0", "v0.16.0", ""),
              ]) == "TFFTFTFF",
              "Updates are offered once, for this computer, with checksums")
}
