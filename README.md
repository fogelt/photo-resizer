# Photo Resizer

A fast desktop app for turning batches of photos into web-ready copies without
losing quality. Drop in 50+ images, choose a folder name, and go.

## Download

Grab the latest installer for your platform from the
[Releases page](https://github.com/fogelt/photo-resizer/releases):

- **Windows** — `.exe` installer
- **macOS** — `.dmg`: choose **aarch64** for Apple Silicon or **x64** for Intel
  (drag the app into Applications)
- **Linux** — `.deb` package or `.AppImage`

On macOS, the app is not notarized. The first time you open it, macOS may
block it: open **System Settings → Privacy & Security** and click **Open
Anyway** next to Photo Resizer.

## Use

1. Drop photos or whole folders onto the window. Click the drop zone (or press
   **⌘O** on macOS, **Ctrl+O** on Windows/Linux) to browse instead.
2. Check **Save to**: the new folder is created next to the dropped photos by
   default. Press **Choose…** to pick another place, and type a folder name
   (`web-ready` is prefilled).
3. Pick a **long edge** — 1200, 1600, 1920, 2560 or 3840 px — or type your own
   size (100–20000 px).
4. Press **Resize N images** (or Enter in the folder name, or ⌘/Ctrl+Enter).
   Press **Cancel** (or Esc) to stop a big batch; finished files are kept.
5. Press **Open folder** when it finishes.

You can keep adding files while the app is open and remove single files from
the list with the × next to them. Pressing resize again only processes the
photos that are not finished yet, so adding a few more photos never duplicates
the ones already done; **Resize all again** redoes the whole list on purpose.
Changing a setting marks the list as not resized yet. Hidden files such as
`.DS_Store` and `._` files from memory cards are ignored.

On Windows and Linux you can also drop photos onto the program icon (or pass
paths on the command line) to start with them already in the list.

Use the flags in the top-right to switch between English and Svenska. The
language, long edge, JPEG quality and metadata choice are remembered; the reset
button next to the quality restores the default of 92.

## What it does

- Caps the longest edge at the size you choose (default **1920 px**) and never
  enlarges images.
- Keeps the original format and uses high-quality Lanczos3 resizing.
- Re-encodes JPEGs at the quality you choose (default 92).
- Always keeps the embedded **colour profile** (Adobe RGB, Display P3, …) so
  colours look the same as in your editor.
- **Keep EXIF** (on by default) keeps camera details, capture date and
  copyright. Turn it off to strip EXIF, GPS location, XMP and IPTC before
  sending photos to a customer. (Resized files carry over EXIF and the colour
  profile only; XMP/IPTC blocks are not copied into resized files.)
- Fixes photos that are rotated with EXIF orientation, and resets the tag so
  viewers do not rotate them twice.
- Copies images that already fit byte-for-byte, so they stay untouched (unless
  you changed the JPEG quality). With metadata stripping on, small JPEGs are
  cleaned without re-encoding.
- Creates a new folder with your chosen name and never overwrites existing
  files (duplicates get ` (2)`, ` (3)`, and so on). Files are written to a
  temporary name first, so an interrupted batch never leaves half-written
  photos behind.
- Processes images in parallel and reports progress, time left, the total size
  before and after, skipped files, and errors without stopping the whole batch.

## Supported formats

JPG, PNG, WebP, TIFF, BMP, ICO, TGA, QOI, DDS, HDR, Farbfeld, and PNM.

GIFs are not resized because that would drop their animation. HEIC and AVIF are
not supported.
