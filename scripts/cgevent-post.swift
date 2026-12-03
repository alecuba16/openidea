// CGEventPostToPid spike helper, round 8 harness item.
// Posts key / chord / click events at a single pid, no focus change.
// Bear's ANALYSIS.md section 2: targeted posting must not move frontmost.
//
// Usage:
//   cgevent-post --pid <pid> --key <keycode>            one key-down/key-up pair
//   cgevent-post --pid <pid> --keys <kc>[,<kc>...]      sequence of pairs
//   cgevent-post --pid <pid> --chord cmd+<keycode>      modifier held across the pair
//   cgevent-post --pid <pid> --click <x>,<y>            left-down/up at global point
//   cgevent-post --pid <pid> --clicks <x>,<y[;x,y...]>  click sequence
//   add --system to any of the above to use CGEventPost (system-wide, lands on
//   whatever is frontmost) instead of PostToPid. Control runs only.
//
// Keycodes here are hardware virtual keys (HIToolbox Events.h), so cmd+b is
// --chord cmd+0x0B, plain "i" is --key 0x22.

import CoreGraphics
import Foundation

let args = CommandLine.arguments
var pid: pid_t = 0
var systemWide = false

func fail(_ msg: String) -> Never {
    FileHandle.standardError.write(("cgevent-post: \(msg)\n").data(using: .utf8)!)
    exit(2)
}

var i = 1
var pending: [(String, String)] = []
let valueless: Set<String> = ["--system"]
while i < args.count {
    if valueless.contains(args[i]) {
        pending.append((args[i], ""))
        i += 1
    } else {
        pending.append((args[i], i + 1 < args.count ? args[i + 1] : ""))
        i += 2
    }
}
for (flag, value) in pending {
    if flag == "--pid" {
        guard let p = Int32(value) else { fail("bad pid: \(value)") }
        pid = p
    } else if flag == "--system" {
        systemWide = true
    }
}
if pid == 0 { fail("need --pid <n>") }

let cmdMask = CGEventFlags.maskCommand
let shiftMask = CGEventFlags.maskShift
let optMask = CGEventFlags.maskAlternate
let ctrlMask = CGEventFlags.maskControl

func flags(_ name: String) -> CGEventFlags {
    switch name.lowercased() {
    case "cmd", "command": return cmdMask
    case "shift": return shiftMask
    case "opt", "option", "alt": return optMask
    case "ctrl", "control": return ctrlMask
    default: return []
    }
}

func postKey(_ keycode: CGKeyCode, _ modifiers: CGEventFlags) {
    guard let down = CGEvent(keyboardEventSource: nil, virtualKey: keycode, keyDown: true) else {
        fail("cannot create key-down event")
    }
    down.flags = modifiers
    guard let up = CGEvent(keyboardEventSource: nil, virtualKey: keycode, keyDown: false) else {
        fail("cannot create key-up event")
    }
    up.flags = modifiers
    if systemWide {
        down.post(tap: .cghidEventTap)
        up.post(tap: .cghidEventTap)
    } else {
        down.postToPid(pid)
        up.postToPid(pid)
    }
}

func postClick(_ x: CGFloat, _ y: CGFloat) {
    let point = CGPoint(x: x, y: y)
    guard let down = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: point, mouseButton: .left) else {
        fail("cannot create mouse-down event")
    }
    guard let up = CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: point, mouseButton: .left) else {
        fail("cannot create mouse-up event")
    }
    if systemWide {
        down.post(tap: .cghidEventTap)
        up.post(tap: .cghidEventTap)
    } else {
        down.postToPid(pid)
        up.postToPid(pid)
    }
}

func parseKeycode(_ s: String) -> CGKeyCode {
    // accept 0x-prefixed hex or plain decimal
    let cleaned = s.lowercased().hasPrefix("0x") ? String(s.dropFirst(2)) : s
    let radix = s.lowercased().hasPrefix("0x") ? 16 : 10
    guard let v = UInt32(cleaned, radix: radix).map(UInt16.init) ?? Int(s).map(UInt16.init) else {
        fail("bad keycode: \(s)")
    }
    return CGKeyCode(v)
}

func parsePoint(_ s: String) -> (CGFloat, CGFloat) {
    let parts = s.split(separator: ",").map { Double($0) }
    guard parts.count == 2, let x = parts[0], let y = parts[1] else { fail("bad point: \(s)") }
    return (CGFloat(x), CGFloat(y))
}

var posted = 0
for (flag, value) in pending {
    switch flag {
    case "--pid":
        continue
    case "--key":
        postKey(parseKeycode(value), [])
        posted += 1
    case "--keys":
        for kc in value.split(separator: ",") {
            postKey(parseKeycode(String(kc)), [])
            posted += 1
        }
    case "--chord":
        // form: mod[+mod]*+keycode, e.g. cmd+0x0B, cmd+shift+0x09
        let parts = value.split(separator: "+").map(String.init)
        guard parts.count >= 2 else { fail("chord needs mod+keycode: \(value)") }
        var mods: CGEventFlags = []
        for m in parts.dropLast() { mods.insert(flags(m)) }
        postKey(parseKeycode(parts.last!), mods)
        posted += 1
    case "--click":
        let (x, y) = parsePoint(value)
        postClick(x, y)
        posted += 1
    case "--clicks":
        for pt in value.split(separator: ";") {
            let (x, y) = parsePoint(String(pt))
            postClick(x, y)
            posted += 1
        }
    case "--frontmost-check", "--help", "-h", "--system":
        continue
    default:
        fail("unknown flag: \(flag)")
    }
}
print("posted \(posted) event pair(s) to pid \(pid)")