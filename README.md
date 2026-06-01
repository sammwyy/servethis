# servethis

A small, self-contained HTTP file server with a clean Drive-like web UI.
The web assets are embedded into the binary, so the only thing you need to
run it is the single `servethis` executable.

## Install

```
cargo install servethis
```

## Usage

```
servethis                          serve the current directory
servethis ./path/to/another/dir    serve a specific directory
servethis --port 3000              listen on a custom port
servethis --host 0.0.0.0           bind to all interfaces
servethis --password "MyPassword"  require a password to access
servethis --allow-upload           allow uploading files through the UI
servethis --allow-index            allow directory listing (the file browser)
```

Flags can be combined, for example:

```
servethis ./shared --host 0.0.0.0 --port 8000 --password secret --allow-upload
```

## Configuration

On the first run servethis creates a configuration folder named `servethis`
inside the user configuration directory:

- Windows: `%APPDATA%\servethis\`
- Linux: `~/.config/servethis/`
- macOS: `~/Library/Application Support/servethis/`

Inside that folder a `default.toml` file is written with the default values
used whenever a flag is not given on the command line. The served path is the
only value that is never read from the file: it must always come from the
command line, defaulting to the current directory.

Example `default.toml`:

```toml
port = 8080
host = "127.0.0.1"
allow_upload = false
allow_index = true
# password = "set a password here to protect the server"
```

A boolean flag on the command line can only turn a feature on. To enable a
feature by default for every run, set it in `default.toml` instead.

## Thumbnails and cache

Thumbnails for image files are generated on demand and stored under a `cache`
folder inside the configuration directory. Each cached thumbnail is named with
a hash of the source path together with its size and modification time, so the
cache stays valid when files change.

## Features

- Responsive monochrome interface with light and dark themes.
- Grid and list view modes.
- Folder tree sidebar that appears when you are inside a subdirectory.
- Inline preview for images, video, audio, PDF and text or code files.
- Range requests for smooth audio and video seeking.
- Recursive search from the current folder.
- Optional uploads through a button or by drag and drop.
- Optional password protection.

## License

MIT
