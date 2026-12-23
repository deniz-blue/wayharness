# wayharness

A headless Wayland compositor for tests and agents. Run a GUI app in it, then list its windows, screenshot them, resize them, send input and read the accessibility tree from the command line. Everything prints JSON.

## Install

- `cargo install --git https://github.com/deniz-blue/wayharness`
- Build needs `pixman`, `libxkbcommon` and `libgbm` development files
- GPU rendering needs EGL and a render node in `/dev/dri` at run time
- Accessibility needs `dbus-daemon` and `at-spi2-core` at run time; without them everything else still works

## Start

- `wayharness serve [--size WxH] [--renderer auto|gpu|cpu]`: start a compositor on a free `wayharness-N` (size default 1280x720), stop it with Ctrl-C
  - `{"display":"wayharness-0","control":"/run/user/1000/wayharness-0.ctl","session_bus":"unix:path=/run/user/1000/wayharness-0.d/bus","renderer":"gpu"}`
  - Start a client with `WAYLAND_DISPLAY=wayharness-0 DBUS_SESSION_BUS_ADDRESS=<session_bus> CLIENT`
- `wayharness run [--size WxH] [--renderer auto|gpu|cpu] -- CMD…`: start one, run CMD with `WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS` and `WAYHARNESS` set, stop it when CMD exits, exit with CMD's status
- Every command below needs `--display NAME` or `WAYHARNESS=NAME`; `serve` also takes them to pick the name
- Errors go to stderr with a nonzero exit

## Renderer

- `--renderer auto` (default): GPU when a render node opens and EGL works, CPU otherwise
- `--renderer gpu`: composite and screenshot on the GPU, clients may hand over dmabufs (`zwp_linux_dmabuf_v1`); fails when there is no usable GPU
- `--renderer cpu`: pixman, clients must use `wl_shm` buffers; GL clients fall back to software rendering
- `WAYHARNESS_RENDERER` sets the default

## Windows

- `wayharness list`
  - `[{"app_id":"zenity","height":249,"id":1,"pid":4242,"title":"Entry test","width":300}]`
- `wayharness resize-window ID WIDTH HEIGHT`: ask the window to resize, returns once it has
- `wayharness screenshot ID PATH`: PNG of one window

## Input

- Coordinates are window-relative (X, Y from the window's top left), one seat per server
- A window gets keyboard focus when it first shows and whenever `key` or `type` targets it; the focused window is the active one
- `wayharness move-pointer ID X Y`
- `wayharness click ID X Y [--button left|right|middle]`
- `wayharness scroll ID X Y DX DY`: positive DY scrolls down
- `wayharness key ID KEYS`: xkb key names joined with `+`, e.g. `Return`, `Control_L+a`
- `wayharness type ID TEXT`
- Keymap follows `XKB_DEFAULT_LAYOUT`

## Accessibility

- Each server has its own session bus and AT-SPI bus; the tree holds only the apps started in it
- A window is matched to its AT-SPI application by process id
- `wayharness accessibility-tree ID`: the window's tree, nested through `children`
  - `{"path":"/org/a11y/atspi/accessible/2147483650","role":"button","name":"Press","states":["enabled","focusable","sensitive","showing","visible"],"extents":{"x":0,"y":41,"width":80,"height":33},"actions":["Press","Set Focus"]}`
  - `path` identifies the node for the commands below; `description`, `extents`, `actions`, `value` and `text` appear when the node has them
  - `extents` are relative to the window: AT-SPI on Wayland has no screen coordinates
- `wayharness accessibility-action ID PATH [NAME]`: run an action, the first one without NAME
- `wayharness accessibility-set-text ID PATH TEXT`: replace the text of an editable node
- `wayharness accessibility-focus ID PATH`
- Tested with Qt 6 and GTK 4 apps; they register themselves, the server only switches toolkit accessibility on
- What a node reports (names, extents, supported actions) is up to the toolkit; GTK 4 has no focus action
- GTK 4 (4.24) measures each node from its parent's content box, so its extents are short by the padding of every ancestor
- A command fails if the app does not answer within 5 seconds

## Limits

- No `wl_drm`; GPU clients need `zwp_linux_dmabuf_v1`
- One fixed output, set at launch
- `xdg-shell` windows only; popups are configured but not rendered or listed
- Screenshots are of one window, not the whole output
- No clipboard or drag and drop; the data device exists so GTK 4 starts
- Linux only

## Tests

- `cargo test`
- `WAYHARNESS_RENDERER=gpu cargo test` or `=cpu` runs everything on one renderer
- GPU tests need a render node, `eglinfo`, `es2gears_wayland` and `vkcube`; they are skipped without them
- Accessibility tests need `zenity` (GTK 4); they are skipped without it
