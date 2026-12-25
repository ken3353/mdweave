# mdweave

A Markdown editor for Windows, Linux and macOS.

## Features

- Edit, Preview, Split and Hybrid views
- Tabs that restore unsaved text on restart
- HTML and PDF export
- Common Asian and Unicode text encodings
- 8 themes and 8 interface languages

## Quickstart

Install [Rust](https://rustup.rs) 1.95 or later, then run the commands for your system in the project folder.

### Windows

Requires the Visual Studio C++ Build Tools and a Windows SDK, which the Rust installer offers to add.

```powershell
cargo run --release
```

### Linux

On Debian or Ubuntu:

```sh
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libxkbcommon-x11-0 zenity
cargo run --release
```

### macOS

Install the Xcode Command Line Tools and wait for them to finish:

```sh
xcode-select --install
```

Then:

```sh
cargo run --release
```
