// filmcraft-apple-ai: FilmCraft's bridge to Apple Intelligence.
//
//   filmcraft-apple-ai status     → {"available": bool, "reason": str?}
//   filmcraft-apple-ai generate   ← {"system": str, "prompt": str}   → {"text": str} | {"error": str}
//   filmcraft-apple-ai classify   ← {"images": [path]}               → {"labels": [[str]]}
//
// Everything runs on this Mac: Apple's on-device foundation model (FoundationModels, macOS 26 or
// later, Apple silicon, Apple Intelligence turned on) and Vision's image classifier.

import Foundation
import Vision
#if canImport(FoundationModels)
import FoundationModels
#endif

func emit(_ object: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: object, options: []) {
        FileHandle.standardOutput.write(data)
        FileHandle.standardOutput.write("\n".data(using: .utf8)!)
    } else {
        print("{\"error\":\"could not encode the answer\"}")
    }
}

func readInput() -> [String: Any] {
    let data = FileHandle.standardInput.readDataToEndOfFile()
    if data.isEmpty { return [:] }
    return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
}

// MARK: - Foundation model

#if canImport(FoundationModels)
@available(macOS 26.0, *)
func availabilityReason() -> String? {
    switch SystemLanguageModel.default.availability {
    case .available:
        return nil
    case .unavailable(let reason):
        switch reason {
        case .deviceNotEligible:
            return "this Mac can't run Apple Intelligence (it needs Apple silicon)"
        case .appleIntelligenceNotEnabled:
            return "Apple Intelligence is turned off: turn it on in System Settings ▸ Apple Intelligence & Siri"
        case .modelNotReady:
            return "Apple Intelligence is still downloading its model; try again in a while"
        @unknown default:
            return "Apple Intelligence is not available (\(reason))"
        }
    }
}
#endif

func status() {
    #if canImport(FoundationModels)
    if #available(macOS 26.0, *) {
        if let reason = availabilityReason() {
            emit(["available": false, "reason": reason])
        } else {
            emit(["available": true])
        }
        return
    }
    emit(["available": false, "reason": "Apple's on-device model needs macOS 26 or later"])
    #else
    emit(["available": false, "reason": "this helper was built without the FoundationModels framework (build it with Xcode 26 or later)"])
    #endif
}

func generate() async {
    let input = readInput()
    let system = input["system"] as? String ?? ""
    let prompt = input["prompt"] as? String ?? ""
    #if canImport(FoundationModels)
    if #available(macOS 26.0, *) {
        if let reason = availabilityReason() {
            emit(["error": reason])
            return
        }
        do {
            let session = LanguageModelSession(instructions: system)
            let options = GenerationOptions(temperature: 0.4, maximumResponseTokens: 1800)
            let response = try await session.respond(to: prompt, options: options)
            emit(["text": response.content])
        } catch {
            emit(["error": "the on-device model failed: \(error)"])
        }
        return
    }
    emit(["error": "Apple's on-device model needs macOS 26 or later"])
    #else
    emit(["error": "this helper was built without the FoundationModels framework (build it with Xcode 26 or later)"])
    #endif
}

// MARK: - Vision

func classify() {
    let input = readInput()
    let paths = input["images"] as? [String] ?? []
    var all: [[String]] = []
    for path in paths {
        let request = VNClassifyImageRequest()
        let handler = VNImageRequestHandler(url: URL(fileURLWithPath: path), options: [:])
        do {
            try handler.perform([request])
            let labels = (request.results ?? [])
                .filter { $0.confidence >= 0.25 }
                .sorted { $0.confidence > $1.confidence }
                .prefix(6)
                .map { $0.identifier.replacingOccurrences(of: "_", with: " ") }
            all.append(Array(labels))
        } catch {
            all.append([])
        }
    }
    emit(["labels": all])
}

let command = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "status"
switch command {
case "status":
    status()
case "generate":
    await generate()
case "classify":
    classify()
default:
    emit(["error": "unknown command \(command) (status, generate, classify)"])
    exit(2)
}
