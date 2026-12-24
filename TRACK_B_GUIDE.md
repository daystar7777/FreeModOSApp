# FreeModOS Native `uitk` Rust App Developer Guide (Track B/C)

Every Track B/C app lives in `/Users/exa/work/FreeModOS/appstore-apps/crates/<id>/` and compiles for BOTH:
1. Host tests (`cargo test`) — all core logic, parsers, algorithms, state transitions, and layout hit-testing run natively on macOS with `std`.
2. FreeModOS bare-metal x86_64 (`cargo build --release --target x86_64-unknown-none`) — `#![cfg_attr(target_os = "none", no_std)]` `#![cfg_attr(target_os = "none", no_main)]`.

## CRITICAL Environment Variables (ALWAYS set these!)
```bash
export PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH"
export CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo"
export CARGO_BUILD_JOBS=4
```
Note: `.cargo/config.toml` already exists at `/Users/exa/work/FreeModOS/appstore-apps/.cargo/config.toml` with the required `x86_64-unknown-none` PIC/no-pie rustflags.

## Exact `Cargo.toml` Template
```toml
[package]
name = "<id>"
version = "0.1.0"
edition = "2021"

[dependencies]
gui-core = { path = "../../../appstore-sdk/user/gui-core" }
# Optional: libm = { version = "0.2.16", default-features = false } (if math needed; avoid float in GUI painting)
# Optional (for network apps):
# fetch = { path = "../../../appstore-sdk/user/fetch" }

[target.'cfg(target_os = "none")'.dependencies]
abi = { path = "../../../appstore-sdk/shared/abi" }
winproto = { path = "../../../appstore-sdk/shared/winproto" }
uitk = { path = "../../../appstore-sdk/user/uitk" }
userlib = { path = "../../../appstore-sdk/user/userlib", features = ["alloc", "verbose-panic"] }
```

## Exact `src/main.rs` Skeleton (proven pattern from `user/calc/src/main.rs`)
```rust
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine; // Pure logic (compiles on host for `cargo test` AND on target_os = "none")

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        desktop_theme, fonts, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent, TITLEBAR_H,
    };
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    const WIDTH: u32 = 760;
    const HEIGHT: u32 = 520;

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(110, 70, WIDTH, HEIGHT, WS_VISIBLE, 0, "App Title")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        // ... initialize state, draw initial frame ...
        // Inside draw:
        // let mut surf = client.surface_mut(&win);
        // widgets::draw_window_frame(&mut surf, &font, "App Title", win.active, true);
        // ... draw panels, buttons, text ...
        // drop(surf);
        // let _ = client.commit_full(&mut win);
        //
        // Event loop:
        // loop {
        //   let mut redraw = false;
        //   for ev in client.drain_events() {
        //     client.apply_event_to_window(&mut win, &ev);
        //     if client.handle_caption_minimize(&win, &ev, false) { continue; }
        //     match ev {
        //       UiEvent::Disconnected => return 0,
        //       UiEvent::CloseRequest(_) => { let _ = client.destroy_window(win.wid); return 0; }
        //       UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => redraw = true,
        //       UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => { ... }
        //       UiEvent::Pointer(p) => {
        //         if p.kind == POINTER_KIND_DOWN && p.buttons & MK_LBUTTON != 0 {
        //           if win.close_btn_rect().contains_point(p.x, p.y) {
        //             let _ = client.destroy_window(win.wid);
        //             return 0;
        //           }
        //           if win.is_in_titlebar(p.x, p.y) { drag = Some((p.x, p.y)); }
        //         } ...
        //       }
        //       _ => {}
        //     }
        //   }
        //   if redraw { draw(...); }
        //   client.maybe_send_idle_ack(win.pending_commit);
        //   if client.is_disconnected() || client.wait_forever().is_err() { return 0; }
        // }
        0
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
```

## Available `gui_core` & `uitk` Helpers
- `SurfaceMut`:
  - `surf.bounds() -> Rect`
  - `surf.fill_rect(rect, color)`
  - `surf.fill_rounded_rect(rect, radius, color)`
  - `surf.draw_rounded_outline(rect, radius, color)`
  - `surf.draw_rect_outline(rect, color, thickness)`
  - `surf.put_rgb(x, y, color)`
  - `surf.fill_circle(cx, cy, r, color, clip)`
  - `surf.draw_text_8x16(&font, x, y, text, fg, bg_opt, clip)`
- `uitk::fonts`:
  - `fonts::draw_text(&mut surf, &font, fonts::Weight::Regular | Bold, 14, x, y, text, color, clip)` (supports UTF-8 & Korean!)
  - `fonts::text_width(fonts::Weight::Regular, 14, text) -> i32`
- `uitk::widgets`:
  - `widgets::draw_window_frame(&mut surf, &font, title, active, true)`
  - `widgets::draw_button(&mut surf, &font, rect, label, primary)`
  - `widgets::draw_text_input(&mut surf, &font, rect, text, focused)`
- `uitk::theme` & `desktop_theme().palette()`:
  - `Color::from_xrgb_u32(p.surface | p.raised | p.inset | p.line | p.text | p.muted | p.accent | p.selection | p.on_selection | p.danger | p.success)`
- File I/O on FreeModOS (`userlib::syscall`):
  - `syscall::mkdir(b"/home/.appdata/<id>")` (returns `Ok(()) | Err(Errno::EEXIST)`)
  - `syscall::open(path.as_bytes(), abi::O_RDONLY)` / `abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC`
  - `syscall::read(fd, &mut buf)`, `userlib::io::write_all(fd, data)`, `syscall::close(fd)`
  - `syscall::open(dir.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY)` + `syscall::readdir_ex(fd, &mut ent)` (`abi::DirEntryEx::EMPTY`, `ent.name_bytes()`, `ent.is_dir != 0`)
  - `syscall::rename(old.as_bytes(), new.as_bytes())`, `syscall::unlink(path.as_bytes())`
  - `syscall::clock_ns() -> u64`, `syscall::ticks() -> u64`
- Clipboard (`uitk::clipboard`):
  - `uitk::clipboard::fs_get(uitk::clipboard::CF_UTF8)` / `fs_set(...)` / `fs_sequence()`
  - Or `client.clipboard_get(...)` / `client.clipboard_set(...)`
- Networking (`fetch::net::NetClient` + `fetch::http::parse_url`, only when `network` cap declared):
  - Always use bounded `NetClient::connect_until(syscall::clock_ns().saturating_add(5_000_000_000))` so offline/restricted QEMU never hangs the UI! Always keep the UI responsive with rich local/offline functionality even when offline!

## UI & Packaging Requirements
- Window size: fit comfortably inside 1024×768 (e.g., 720–860 px wide, 500–620 px tall), positioned around `(80..130, 50..80)` so it paints prominently on screen.
- Rich, clean, high-contrast dark-glass UI with sidebar/tabs/buttons/status bar so the screenshot immediately looks like a real desktop app.
- Must handle mouse clicks + keyboard shortcuts gracefully without EVER panicking (`no unwrap()` on user input or syscalls!).
- Build & package command:
  ```bash
  cd /Users/exa/work/FreeModOS/appstore-apps/crates/<id>
  PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \
    CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo" \
    cargo test && \
  PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \
    CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo" \
    cargo build --release --target x86_64-unknown-none && \
  /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \
    /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \
    --id <id> --version 0.1.0 \
    --elf /Users/exa/work/FreeModOS/appstore-sdk/build/cargo/x86_64-unknown-none/release/<id>
  ```
