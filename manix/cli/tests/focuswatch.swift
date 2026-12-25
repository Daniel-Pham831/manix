// Watches which process is in front, which own a window, on screen or not, and which have a Dock
// icon, until its input closes. Then prints the process numbers it saw. It never opens a window,
// sends an event or asks for a permission.
import AppKit

struct PSN { var high: UInt32 = 0, low: UInt32 = 0 }
typealias FrontCall = @convention(c) (UnsafeMutableRawPointer) -> Int32
typealias PidCall = @convention(c) (UnsafeMutableRawPointer, UnsafeMutableRawPointer) -> Int32

// The window server itself is asked, because AppKit answers from a copy that may be old.
func symbol(_ library: String, _ name: String) -> UnsafeMutableRawPointer {
    guard let found = dlopen(library, RTLD_NOW).flatMap({ dlsym($0, name) }) else {
        print("{\"error\": \"this macOS has no \(name)\"}")
        exit(1)
    }
    return found
}
let frontCall = unsafeBitCast(symbol("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", "_SLPSGetFrontProcess"), to: FrontCall.self)
let pidCall = unsafeBitCast(symbol("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices", "GetProcessPID"), to: PidCall.self)

var front = Set<pid_t>(), windows = Set<pid_t>(), dock = Set<pid_t>()
var samples = 0, longestGap = 0.0, last = Date()
let notes = NSWorkspace.shared.notificationCenter
notes.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: nil) { note in
    if let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication { front.insert(app.processIdentifier) }
}

var open = true
Thread.detachNewThread {
    while readLine() != nil {}
    open = false
}
print("ready")
fflush(stdout)
while open {
    var process = PSN(), pid: pid_t = 0
    if frontCall(&process) == 0, pidCall(&process, &pid) == 0 { front.insert(pid) }
    if samples % 4 == 0 {
        for window in CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? [] {
            if let owner = window[kCGWindowOwnerPID as String] as? Int { windows.insert(pid_t(owner)) }
        }
        for app in NSWorkspace.shared.runningApplications where app.activationPolicy == .regular { dock.insert(app.processIdentifier) }
    }
    samples += 1
    RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.005))
    longestGap = max(longestGap, Date().timeIntervalSince(last))
    last = Date()
}
let result: [String: Any] = ["front": front.sorted(), "windows": windows.sorted(), "dock": dock.sorted(), "samples": samples, "longest_gap": longestGap]
print(String(data: try! JSONSerialization.data(withJSONObject: result), encoding: .utf8)!)
