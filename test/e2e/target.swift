// The window of target.ps1 for macOS: a separate AppKit app that writes what happens to it to stdout, one JSON object per line.
import AppKit

func say(_ event: String, _ data: Any) {
  let line = try! JSONSerialization.data(withJSONObject: ["event": event, "data": data])
  FileHandle.standardOutput.write(line + Data([10]))
}

final class Window: NSWindow {
  override var canBecomeKey: Bool { true }
  override var canBecomeMain: Bool { true }
}
final class Flipped: NSView {
  var fill = NSColor.white
  override var isFlipped: Bool { true }
  override func draw(_ r: NSRect) { fill.setFill(); bounds.fill() }
}
final class Dot: NSView {
  override var isFlipped: Bool { true }
  override func acceptsFirstMouse(for e: NSEvent?) -> Bool { true }
  override func draw(_ r: NSRect) { NSColor(srgbRed: 214 / 255, green: 0, blue: 147 / 255, alpha: 1).setFill(); bounds.fill() }
  override func mouseDown(with e: NSEvent) { let p = convert(e.locationInWindow, from: nil); say("dot", ["x": p.x, "y": p.y, "button": "Left"]) }
}

final class Bench: NSObject, NSApplicationDelegate, NSTextFieldDelegate, NSTextViewDelegate, NSTableViewDataSource, NSTableViewDelegate {
  var window: Window!
  let to = NSTextField(), pin = NSSecureTextField(), dot = Dot(), table = NSTableView(), shelf = NSScrollView()

  func applicationDidFinishLaunching(_ n: Notification) {
    let menu = NSMenu(), item = NSMenuItem(), edit = NSMenu(title: "Edit")
    edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
    item.submenu = edit
    menu.addItem(NSMenuItem())
    menu.addItem(item)
    NSApp.mainMenu = menu

    let screen = NSScreen.screens[0].frame
    window = Window(contentRect: screen, styleMask: [.borderless], backing: .buffered, defer: false)
    window.title = "Glyphs test bench"
    let stage = Flipped(frame: NSRect(origin: .zero, size: screen.size))
    stage.fill = NSColor(srgbRed: 222 / 255, green: 229 / 255, blue: 235 / 255, alpha: 1)
    window.contentView = stage
    let left = screen.width / 2 - 460
    // Small screens have no room for the space above.
    let top: CGFloat = screen.height < 980 ? 40 : 170
    let card = Flipped(frame: NSRect(x: left, y: top, width: 920, height: 560))
    stage.addSubview(card)

    for (text, y) in [("New message", 28), ("To", 96), ("Message", 150), ("PIN", 344)] {
      let l = NSTextField(labelWithString: text)
      l.textColor = .black
      l.frame = NSRect(x: 40, y: y, width: 90, height: 22)
      card.addSubview(l)
    }
    to.frame = NSRect(x: 130, y: 92, width: 740, height: 28)
    to.setAccessibilityLabel("To")
    to.delegate = self
    card.addSubview(to)
    let scroll = NSScrollView(frame: NSRect(x: 130, y: 148, width: 740, height: 170))
    let body = NSTextView(frame: NSRect(x: 0, y: 0, width: 740, height: 170))
    body.setAccessibilityLabel("Message body")
    body.delegate = self
    body.autoresizingMask = [.width]
    for off in [\NSTextView.isAutomaticQuoteSubstitutionEnabled, \.isAutomaticDashSubstitutionEnabled, \.isAutomaticTextReplacementEnabled, \.isAutomaticSpellingCorrectionEnabled, \.isAutomaticTextCompletionEnabled] { body[keyPath: off] = false }
    scroll.documentView = body
    card.addSubview(scroll)
    pin.frame = NSRect(x: 130, y: 340, width: 220, height: 28)
    pin.setAccessibilityLabel("PIN")
    pin.delegate = self
    card.addSubview(pin)
    for (text, x, width) in [("Send message", 130, 190), ("Save draft", 340, 160), ("Delete", 520, 130)] {
      let b = NSButton(title: text, target: self, action: #selector(pressed(_:)))
      b.frame = NSRect(x: x, y: 420, width: width, height: 42)
      card.addSubview(b)
    }
    dot.frame = NSRect(x: 790, y: 470, width: 40, height: 40)
    card.addSubview(dot)

    shelf.frame = NSRect(x: left, y: top + 590, width: 920, height: min(200, screen.height - top - 600))
    let column = NSTableColumn(identifier: .init("c"))
    column.width = 900
    table.addTableColumn(column)
    table.headerView = nil
    table.dataSource = self
    table.delegate = self
    table.setAccessibilityLabel("Recent")
    shelf.documentView = table
    shelf.hasVerticalScroller = true
    shelf.contentView.postsBoundsChangedNotifications = true
    NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: shelf.contentView, queue: .main) { _ in
      say("scrolled", Int(self.shelf.contentView.bounds.origin.y / 20))
    }
    stage.addSubview(shelf)

    window.makeKeyAndOrderFront(nil)
    NSApp.activate(ignoringOtherApps: true)
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
      say("ready", ["pid": Int(getpid()), "dotX": left + 790 + 20, "dotY": top + 470 + 20])
    }
    // Leaves by itself if the test runner disappears.
    DispatchQueue.main.asyncAfter(deadline: .now() + 280) { NSApp.terminate(nil) }
  }

  @objc func pressed(_ b: NSButton) { say("button", b.title) }
  func controlTextDidChange(_ n: Notification) {
    if n.object as? NSTextField === pin { say("pin", pin.stringValue.count) } else { say("to", to.stringValue) }
  }
  func textDidChange(_ n: Notification) { say("body", (n.object as! NSTextView).string) }
  func numberOfRows(in t: NSTableView) -> Int { 80 }
  func tableView(_ t: NSTableView, viewFor c: NSTableColumn?, row: Int) -> NSView? { NSTextField(labelWithString: "Conversation \(row + 1)") }
}

let app = NSApplication.shared, bench = Bench()
app.setActivationPolicy(.regular)
app.delegate = bench
app.run()
