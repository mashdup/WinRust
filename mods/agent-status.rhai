// name: Agent status
// author: Tejas-MD
// description: shows what Claude Code is doing (thinking, a tool, idle) as a pill on the bar; needs the topbar-agent-status Claude mod

// The Claude half (install it in Claude Code): https://github.com/Tejas-MD/topbar-agent-status
// It writes `status = ...` into this mod's settings file
// (%APPDATA%\WinRust\mods\settings\agent-status.ini); setting() reads it fresh every time.
// The first run creates that file, empty, which hides the pill.
// Each running Claude session renews `until` (a local time like now()'s) every 30 seconds:
// once it has passed, every session is gone (closed, or ended without a word) and the pill hides.
widget "Agent" 2.sec {
    let ends = setting("until", "")
    if ends != "" && now() < ends { setting("status", "") } else { "" }
}
