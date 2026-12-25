# mdweave

A cross-platform Markdown editor written in **Rust** with [egui](https://github.com/emilk/egui).

## Quick keys

On macOS use `Cmd` instead of `Ctrl`.

| Action | Shortcut |
|---|---|
| Edit / Preview / Split / Hybrid | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` |
| New tab / Close tab | `Ctrl+N` / `Ctrl+W` |
| Cycle mode | `Ctrl+E` |
| Toggle sync scroll | `Ctrl+Shift+L` |
| Bold / Italic / Code / Link | `Ctrl+B` / `Ctrl+I` / `` Ctrl+` `` / `Ctrl+K` |

## Features

- [x] Live preview with synchronised scrolling
- [x] Hybrid mode: Markdown renders as you type
- [x] Unsaved text survives a restart
- [x] Multiple UI languages (menu **Language**)
- [x] Multiple themes (menu **Theme**)
- [ ] An unchecked task

```rust
fn main() {
    println!("Hello, Markdown!");
}
```

> Drag & drop a `.md` file onto the window to open it.
