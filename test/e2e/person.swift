// The hands and eyes of the person at a Mac, for test/e2e/desk.mjs: one request a line, one answer a line.
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)

func press(_ code: CGKeyCode) {
  for down in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!.post(tap: .cghidEventTap) }
}

/// The size, the magenta square (its middle and how many pixels), how many are orange and how many are not black.
func look(_ path: String) -> String {
  let image = NSBitmapImageRep(data: try! Data(contentsOf: URL(fileURLWithPath: path)))!.cgImage!
  let w = image.width, h = image.height
  var p = [UInt8](repeating: 0, count: w * h * 4)
  let to = CGContext(data: &p, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: image.colorSpace?.model == .rgb ? image.colorSpace! : CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  to.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
  // The Dock has orange icons of its own. A small screen does not fill the picture that Claude gets, a big one is made smaller.
  let above = min(h, Int(CGDisplayBounds(CGMainDisplayID()).height)) * 85 / 100
  var sx = 0, sy = 0, n = 0, orange = 0, lit = 0, spot = [Int.max, Int.max, 0, 0]
  for i in stride(from: 0, to: p.count, by: 4) {
    let r = Int(p[i]), g = Int(p[i + 1]), b = Int(p[i + 2])
    if r > 185 && g < 60 && b > 115 && b < 180 { sx += i / 4 % w; sy += i / 4 / w; n += 1 }
    if r > 230 && g > 50 && g < 110 && b < 50 && i / 4 / w < above { orange += 1; let x = i / 4 % w, y = i / 4 / w; spot = [min(spot[0], x), min(spot[1], y), max(spot[2], x), max(spot[3], y)] }
    if r + g + b > 30 { lit += 1 }
  }
  let of = Double(max(n, 1))
  return "{\"w\":\(w),\"h\":\(h),\"x\":\(Double(sx) / of),\"y\":\(Double(sy) / of),\"n\":\(n),\"orange\":\(orange),\"spot\":\(spot),\"lit\":\(lit)}"
}

print("true")
while let line = readLine() {
  let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
  switch parts[0] {
  case "nudge":
    for _ in 1...4 {
      let p = CGEvent(source: nil)!.location
      CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: p.x + 14, y: p.y + 6), mouseButton: .left)!.post(tap: .cghidEventTap)
      usleep(5000)
    }
    print("true")
  case "key": press(parts[1] == "escape" ? 53 : 90); print("true") // 90: F20
  case "look": print(look(parts[1]))
  default: print("true")
  }
}
