// Child processes of the models code (llama-server and `--list-devices`), and the leash that
// keeps them from outliving the app (windows/Newsroom/ProcessLeash.cs, models.md 1.10).
// Windows puts them in a kill-on-close job object. Here each child gets a small watcher,
// `/bin/sh -c 'read _; kill -9 <pid>'`, whose standard input is a pipe only this app holds:
// when the app ends for any reason the pipe closes, `read` returns and the child is killed.
import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// A running child with its output read line by line.
final class LlamaProcess: @unchecked Sendable {
    let process = Process()
    private let lock = NSLock()
    private var watcher: Process?
    private var leash: Pipe?
    private var exitWaiters: [CheckedContinuation<Void, Never>] = []
    private var exited = false
    private var pending: [String: [UInt8]] = [:]

    /// Starts `exe` with `arguments` in `directory`. `line` gets every line of standard output
    /// and standard error (true for standard error); `exit` runs once when the process ends.
    init(_ exe: String, _ arguments: [String], directory: String,
         line: @escaping @Sendable (String, Bool) -> Void, exit: (@Sendable () -> Void)? = nil) throws {
        process.executableURL = URL(fileURLWithPath: exe)
        process.arguments = arguments
        process.currentDirectoryURL = URL(fileURLWithPath: directory)
        process.standardInput = FileHandle.nullDevice
        let out = Pipe(), err = Pipe()
        process.standardOutput = out
        process.standardError = err
        for (name, pipe) in [("out", out), ("err", err)] {
            let line: @Sendable (String) -> Void = { line($0, name == "err") }
            pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
                let data = handle.availableData
                if data.isEmpty {
                    handle.readabilityHandler = nil
                    self?.flush(name, line)
                } else {
                    self?.take(name, data, line)
                }
            }
        }
        process.terminationHandler = { [weak self] _ in
            self?.ended()
            exit?()
        }
        try process.run()
        attachLeash()
    }

    var isRunning: Bool { process.isRunning }

    /// The exit code as .NET reports it: a signal number counts as 128 + signal. Read it only
    /// after the process has ended.
    var exitCode: Int32 {
        process.terminationReason == .uncaughtSignal ? 128 + process.terminationStatus : process.terminationStatus
    }

    private func take(_ stream: String, _ data: Data, _ line: (String) -> Void) {
        lock.lock()
        var buffer = pending[stream] ?? []
        buffer += data
        var lines: [String] = []
        var start = 0
        var i = 0
        while i < buffer.count {
            let b = buffer[i]
            if b == 10 || b == 13 {
                lines.append(String(decoding: buffer[start..<i], as: UTF8.self))
                if b == 13 && i + 1 < buffer.count && buffer[i + 1] == 10 { i += 1 }
                start = i + 1
            }
            i += 1
        }
        pending[stream] = Array(buffer[start...])
        lock.unlock()
        for l in lines { line(l) }
    }

    private func flush(_ stream: String, _ line: (String) -> Void) {
        lock.lock()
        let rest = pending[stream] ?? []
        pending[stream] = []
        lock.unlock()
        if !rest.isEmpty { line(String(decoding: rest, as: UTF8.self)) }
    }

    private func ended() {
        lock.lock()
        exited = true
        let waiters = exitWaiters
        exitWaiters = []
        let w = watcher
        watcher = nil
        lock.unlock()
        if let w, w.isRunning { sendSignal(w.processIdentifier, SIGKILL) }
        for c in waiters { c.resume() }
    }

    /// Waits until the process has ended.
    func waitForExit() async {
        await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
            lock.lock()
            if exited || !process.isRunning {
                lock.unlock()
                c.resume()
            } else {
                exitWaiters.append(c)
                lock.unlock()
            }
        }
    }

    /// Kills the process (and its watcher) and waits up to `seconds` for it to end.
    func terminate(wait seconds: Double) {
        lock.lock()
        let w = watcher
        watcher = nil
        lock.unlock()
        if let w, w.isRunning { sendSignal(w.processIdentifier, SIGKILL) }
        if process.isRunning { sendSignal(process.processIdentifier, SIGKILL) }
        let deadline = Date().addingTimeInterval(seconds)
        while process.isRunning && Date() < deadline { usleep(10_000) }
    }

    private func attachLeash() {
        let pid = process.processIdentifier
        guard pid > 0, FileManager.default.isExecutableFile(atPath: "/bin/sh") else { return }
        let pipe = Pipe()
        _ = fcntl(pipe.fileHandleForWriting.fileDescriptor, F_SETFD, FD_CLOEXEC)
        let w = Process()
        w.executableURL = URL(fileURLWithPath: "/bin/sh")
        w.arguments = ["-c", "read _; kill -9 \(pid) 2>/dev/null"]
        w.standardInput = pipe
        w.standardOutput = FileHandle.nullDevice
        w.standardError = FileHandle.nullDevice
        do {
            try w.run()
        } catch {
            return
        }
        lock.lock()
        if exited {
            lock.unlock()
            sendSignal(w.processIdentifier, SIGKILL)
            return
        }
        watcher = w
        leash = pipe
        lock.unlock()
    }
}

@inline(__always) private func sendSignal(_ pid: pid_t, _ signal: Int32) {
    _ = kill(pid, signal)
}

/// Runs a program to its end and returns its exit code and standard output, or nil when it takes
/// longer than `seconds` (it is then killed).
func runCaptured(_ exe: String, _ arguments: [String], directory: String, seconds: Double) async throws -> (code: Int32, output: String)? {
    let output = ModelLines()
    let child = try LlamaProcess(exe, arguments, directory: directory, line: { line, error in if !error { output.add(line) } })
    let finished: Bool = try await withTaskCancellationHandler {
        try await withThrowingTaskGroup(of: Bool.self) { group in
            group.addTask {
                await child.waitForExit()
                return true
            }
            group.addTask {
                try await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
                return false
            }
            defer { group.cancelAll() }
            return try await group.next() ?? false
        }
    } onCancel: {
        child.terminate(wait: 0)
    }
    if !finished {
        child.terminate(wait: 5)
        return nil
    }
    // Give the readers a moment to deliver the last lines.
    try? await Task.sleep(nanoseconds: 50_000_000)
    return (child.exitCode, output.text)
}

/// Lines gathered from a child process.
final class ModelLines: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [String] = []

    func add(_ line: String) {
        lock.lock()
        lines.append(line)
        lock.unlock()
    }

    var text: String {
        lock.lock()
        defer { lock.unlock() }
        return lines.map { $0 + "\n" }.joined()
    }
}
