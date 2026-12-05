// The parts of bringing in files that use macOS itself (windows/RedString/Readers.cs):
// text recognition (Vision) for photos and scanned PDF pages (rendered with PDFKit), and
// converting recordings to 16 kHz mono PCM (AVFoundation) for the local model.
// Not built off macOS; `Readers.none` is used there.
#if os(macOS) && canImport(Vision) && canImport(PDFKit) && canImport(AVFoundation)
import AVFoundation
import CoreGraphics
import CoreMedia
import Foundation
import PDFKit
import Vision

public enum MacReaders {
    /// Readers for `Imports.bring`: Vision for pictures and scanned pages; speech through the
    /// models code (`prepare` loads the model and fails with the editor's message when no
    /// model hears audio; `describe` sends one WAV piece and returns what was said). Pass nil
    /// for `describe` when no model is chosen.
    public static func readers(prepare: (@Sendable () async throws -> Void)?,
                               describe: (@Sendable (String, [UInt8]) async throws -> String)?) -> Readers {
        var r = Readers(picture: { path in try await picture(path) }, pdfPage: { path, index in try await pdfPage(path, index) })
        if let prepare, let describe {
            r.speech = { path, progress in
                try await transcribe(path, progress: progress, prepare: prepare, describe: describe)
            }
        }
        return r
    }

    static func lines(_ request: VNRecognizeTextRequest) -> String {
        (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }

    static func request() -> VNRecognizeTextRequest {
        let r = VNRecognizeTextRequest()
        r.recognitionLevel = .accurate
        r.usesLanguageCorrection = true
        return r
    }

    /// Text recognized in a picture file (EXIF orientation respected), lines joined by `\n`.
    public static func picture(_ path: String) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            let r = request()
            let handler = VNImageRequestHandler(url: URL(fileURLWithPath: path), options: [:])
            try handler.perform([r])
            return lines(r)
        }.value
    }

    /// Renders one page of a PDF (counted from 0) about 2.8 times its size and reads its text.
    public static func pdfPage(_ path: String, _ index: Int) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            guard let document = PDFDocument(url: URL(fileURLWithPath: path)) else {
                throw NewsroomError.invalidData("This PDF file cannot be read.")
            }
            guard index < document.pageCount, let page = document.page(at: index) else { return "" }
            let bounds = page.bounds(for: .mediaBox)
            if bounds.width <= 0 || bounds.height <= 0 { return "" }
            let width = min(max(bounds.width * 2.8, 1200), 4096)
            let scale = width / bounds.width
            let w = Int(width), h = Int(bounds.height * scale)
            guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                          space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return "" }
            context.setFillColor(CGColor(gray: 1, alpha: 1))
            context.fill(CGRect(x: 0, y: 0, width: w, height: h))
            context.scaleBy(x: scale, y: scale)
            page.draw(with: .mediaBox, to: context)
            guard let image = context.makeImage() else { return "" }
            let r = request()
            try VNImageRequestHandler(cgImage: image, options: [:]).perform([r])
            return lines(r)
        }.value
    }

    /// The sound of an audio or video file as 16 kHz mono 16-bit little-endian PCM.
    public static func pcm16k(_ path: String) async throws -> [UInt8] {
        let asset = AVURLAsset(url: URL(fileURLWithPath: path))
        let tracks = try await asset.loadTracks(withMediaType: .audio)
        guard let track = tracks.first else {
            throw NewsroomError.invalidData("macOS cannot read the sound in this file (it has no sound track).")
        }
        return try read(asset, track)
    }

    private static func read(_ asset: AVAsset, _ track: AVAssetTrack) throws -> [UInt8] {
        let reader = try AVAssetReader(asset: asset)
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 16000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
        ]
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        reader.add(output)
        if !reader.startReading() {
            throw NewsroomError.invalidData("macOS cannot read the sound in this file (\(reader.error?.localizedDescription ?? "unknown format")).")
        }
        var pcm: [UInt8] = []
        while let buffer = output.copyNextSampleBuffer() {
            guard let block = CMSampleBufferGetDataBuffer(buffer) else { continue }
            let length = CMBlockBufferGetDataLength(block)
            if length == 0 { continue }
            var bytes = [UInt8](repeating: 0, count: length)
            CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: &bytes)
            pcm += bytes
        }
        if reader.status == .failed {
            throw NewsroomError.invalidData("macOS cannot read the sound in this file (\(reader.error?.localizedDescription ?? "unknown error")).")
        }
        return pcm
    }

    /// Converts a recording and transcribes it in half-minute pieces with times marked.
    public static func transcribe(_ path: String, progress: @escaping @Sendable (String) -> Void,
                                  prepare: () async throws -> Void,
                                  describe: (String, [UInt8]) async throws -> String) async throws -> String {
        progress("Converting the recording")
        let pcm = try await pcm16k(path)
        try await prepare()
        return try await Transcription.transcribe(pcm, progress: progress, describe: describe)
    }
}
#endif
