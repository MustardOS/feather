# Feather

Feather plays Flash games and movies (`.swf`) in Libretro frontends such as
Pickles. It runs Ruffle 0.6.0. At startup Feather tries hardware Vulkan,
then OpenGL ES 3. If both fail, it tries any CPU adapters the system
graphics drivers offered through wgpu. Software rendering requires a
compatible driver and can be slow. The core logs the selected backend,
device type and adapter name.

What plays depends on how much of Flash Ruffle supports and on the device's
graphics driver.

## Games that need more than one file

Some movies load pictures, sound or levels from other files. Put those files
beside the `.swf`, with the same names and folders they had on the website.
Feather never reads files outside that folder and never uses the internet.

Some games check which website they are on, or expect settings from the page
around them. Give them both in a `.json` file named after the movie. For
`Game.swf` that is `Game.swf.json`:

```json
{
  "url": "https://example.com/games/game.swf",
  "parameters": {"level": "1"}
}
```

Both entries are optional. Games save to a `Feather` folder in the frontend's
save folder. Save states are not supported.

## Controls

| Button | Sends |
|---|---|
| D-pad | Arrow keys |
| Left and right stick | Pointer |
| B, A, Y, X | Space, X, Z, C |
| L, R | Shift, left click |
| L2, R2 | Escape, right click |
| L3 | Left click |
| Select | Switches the D-pad between arrow keys and pointer |
| Start | Enter |

Every button, the D-pad and both sticks can be changed in the core options.
A mouse, touch screen and keyboard also work.

## Options

| Option | Choices | Default |
|---|---|---|
| Rendering quality | Low, Medium, High, Best | High |
| Largest picture | 320x240 to 1920x1080 | 1280x960 |
| Drawing size | Movie size, Largest picture | Movie size |
| Frame buffer | 0 to 6 frames | 0 |
| Skip drawing when slow | Enabled, Disabled | Disabled |
| D-pad and both sticks | Arrow keys, WASD, Pointer, Nothing | As above |
| Pointer speed | 50% to 200% | 100% |
| Cursor style | Finger, Arrow, Crosshair | Finger |
| Cursor size | 75% to 200% | 100% |
| Hide idle cursor | Never, 1 to 30 seconds | Never |

Handheld builds start with Low quality and a 640x480 picture. Each buffered
frame adds 1/60 of a second between a press and the picture. The largest
picture, drawing size and frame buffer change after a restart.

## Building

You need Git, a C compiler, Java and a current stable Rust. The first build
downloads Ruffle and applies the changes in `patches`.

```sh
make
make check
```

The core is written to `build/feather_libretro.so`. The check needs Python 3 and
a working graphics driver. Mesa's software driver is enough.

For 64-bit ARM handhelds, build Roux's toolchain and host Rust first, then:

```sh
make handheld
```

That writes `build/handheld/feather_libretro.so`. Roux is expected in `../roux`,
or set `ROUX` to its folder. `make package` also makes
`build/handheld/Feather.muxzip` for the muOS Archive Manager.

`make source` packs Feather, the patched Ruffle and every crate into one archive
in `build`. That archive builds offline and does not need Java.

GitHub builds every push to `main` and keeps the last three builds as releases.
When the version in `Cargo.toml` is new, it also makes a release for it with
that archive. Roux downloads the archive from there and checks its checksum, so
it is never replaced.

## Licence

Feather is under the GNU General Public License, version 3. Ruffle can be used
under the MIT or Apache 2.0 licence. See the [Ruffle source][ruffle].

[ruffle]: https://github.com/ruffle-rs/ruffle/tree/v0.6.0
