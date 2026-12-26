<img src="./images/logo.png" alt="Wordmark of Woxi">

# Woxi

An interpreter for the Wolfram Language powered by Rust.

![Collage of apps using Woxi](images/2026-02-28T1201_collage.png)

You can find the official documentation at
[woxi.ad-si.com/docs](https://woxi.ad-si.com/docs/).


## Features

The initial focus is to implement a subset of the Wolfram Language
so that it can be used for CLI scripting and notebooks.
For example:

```wolfram
#!/usr/bin/env woxi

(* Print the square of 5 random integers between 1 and 9 *)
RandomInteger[{1, 9}, 5] // Map[#^2&] // Map[Print]
```

It has full support for Jupyter Notebooks including graphical output:

![Screenshot of Jupyter Notebook](images/2026-02-12t1501_jupyter.png)

> [!TIP]
> **Try it out yourself in our
> [JupyterLite instance](https://woxi.ad-si.com/jupyterlite/lab/index.html?path=showcase.ipynb)!**

Check out the [CLI tests](./tests/cli) directory
to see all currently supported commands and their expected output.
All tests must pass with Woxi and WolframScript.

Also check out the [functions.csv](./functions.csv) file
for a list of all Wolfram Language functions and their implementation status.

Woxi runs faster than WolframScript as there is no overhead of starting a kernel
and verifying its license.


## Installation

You can easily install it with [Rust's cargo](https://doc.rust-lang.org/cargo/):

```sh
cargo install woxi
```

### Prebuilt Binaries

Every [GitHub release](https://github.com/ad-si/Woxi/releases) ships archives
of the `woxi` CLI and the Woxi Studio notebook editor for
Linux, macOS, and Windows (x86-64 and arm64),
alongside a `SHA256SUMS.txt` to verify them against.

The macOS build of Woxi Studio comes as a `Woxi Studio.app` bundle.
It is not notarized, so macOS quarantines it after the download —
remove the flag once after unzipping:

```sh
xattr -dr com.apple.quarantine "Woxi Studio.app"
```

### JavaScript / Node.js

Woxi is also available [on npm as `woxi-wasm`](https://www.npmjs.com/package/woxi-wasm)
as a WebAssembly build with JavaScript bindings (see [npm/](./npm)):

```sh
npm install woxi-wasm
```

```js
import { evaluate } from "woxi-wasm"
evaluate("Plus[1, 2]")  //=> "3"
```

### Python

Woxi is also available [on PyPI](https://pypi.org/project/woxi/)
as a Python package with pre-built wheels:

```sh
pip install woxi
```

```python
import woxi

woxi.interpret("Plus[1, 2]")  # => '3'
```

See [woxi-py/readme.md](woxi-py/readme.md) for the full Python API.


### From Source

If you want to build Woxi from source, you need to have Rust installed.
You can get it from [rust-lang.org](https://www.rust-lang.org/tools/install).

Clone the repository, build the project, and install it:

```sh
git clone https://github.com/ad-si/Woxi
cd Woxi
make install
```

On macOS, `make install` additionally builds the Woxi Studio notebook editor
and installs it as a `.app` bundle at `/Applications/Woxi Studio.app`,
registered with Launch Services so that `.nb`, `.wl`, and `.wls` files appear
under Finder's "Open With…" menu.
On Linux, `make install-linux-desktop` installs Woxi Studio together with
a desktop entry and icon under `~/.local/share`.
Its windows use `woxi-studio` as X11 `WM_CLASS` and Wayland app id,
so docks and launchers can associate them with the desktop entry.


## Usage

You can use the interpreter directly from the command line:

```sh
woxi eval "1 + 2"
# 3
```

```sh
woxi eval 'StringJoin["Hello", " ", "World!"]'
# Hello World!
```

Or you can run a script:

```sh
woxi run tests/scripts/hello_world.wls
```

Or start an interactive REPL, where definitions and `%` / `Out[]` history
persist across inputs:

```sh
woxi repl
# In[1]:= x = 5
# Out[1]= 5
# In[2]:= x^2
# Out[2]= 25
```


### Local notebook worker

A notebook host such as WLJS can keep a Woxi session alive across cells.
Bind a TCP listener on `127.0.0.1` with an OS-assigned port, generate a
unique session ID, and start a child process with these arguments.

```sh
woxi notebook-worker --connect "$port" --session "$session"
```

The worker connects to that port on IPv4 loopback. It sends
`{"session":"<session ID>"}` first. Check the ID before sending code.
Closing the connection ends the session. Use a separate worker for each
kernel and send only trusted code. The process has regular local file access.

Each request and response is one newline-terminated UTF-8 JSON object.
For example, these are two requests in the same session.

```jsonl
{"id":"a","code":"square[t_] := t^2;"}
{"id":"b","code":"square[7]"}
```

The responses preserve the request IDs.

```jsonl
{"id":"a","outputs":[]}
{"id":"b","outputs":[{"kind":"text","data":"49"}]}
```

Outputs have a `kind` of `text`, `print`, `message`, or `svg`, and string
`data`. An evaluation failure returns `id` and `error` and leaves the worker
ready for another cell. Requests can also specify an absolute `directory`
for `NotebookDirectory[]` and an optional `workingDirectory` for relative
paths. Changing the working directory in a cell persists until the host
switches to another base directory.

Hosts that render numeric sliders and fixed choices can include a `controlOwner` string
identifying the input cell. Reusing it retires that cell's previous
controls. An eligible `Manipulate` then produces a `manipulate` item
whose `data` contains a worker-local `widget` ID, a `controls` array
and an `initial` text or SVG frame. Each slider has a label, minimum
(`min`), maximum (`max`), optional `step`, `initial` position and
`reversed` flag. A choice has a label, a `choices` array of display labels
and a zero-based `initial` index. Hosts omitting `controlOwner` continue to
receive the expression as text.

To redraw, send the widget ID and an ordered list of slider values and
zero-based choice indices. The expressions behind the choices stay in Woxi.
For example, an update and its response might look like this.

```jsonl
{"id":"c","widget":"b:0","values":[4]}
{"id":"c","frame":{"kind":"text","data":"16"}}
```

The worker retains the expression. Updates do not consume an input line
or replace output history. After a restart, evaluate the cell again.


### Jupyter Notebook

You can also use Woxi in Jupyter notebooks.
Install the kernel with:

```sh
woxi install-kernel
```

The kernelspec is embedded in the `woxi` binary,
so this works from any directory and with any installation method.
It is registered with `jupyter kernelspec install` when the `jupyter` command
is available, and written to Jupyter's kernels directory directly otherwise.
Use `--system` to install it for all users instead of only the current one.

Then start the Jupyter server:

```sh
cd examples && jupyter lab
```

Or simply use our
[JupyterLite instance](https://woxi.ad-si.com/jupyterlite/lab/index.html?path=showcase.ipynb).
It runs fully self-contained in your browser and no data is send to the cloud.


### Presentations

Woxi Studio presents notebooks as slideshows, like the FrontEnd's
SlideShow environment.
Insert a "Slide Break" cell (`SlideShowNavigationBar` style) where each slide
starts and press the presentation button in the toolbar (or <kbd>F5</kbd>).
The arrow keys, <kbd>Page Up</kbd>/<kbd>Page Down</kbd>, and <kbd>Space</kbd>
turn the slides, and <kbd>Esc</kbd> ends the slideshow.
Notebooks saved with `ScreenStyleEnvironment -> "SlideShow"` open as
slideshows, and the Markdown, LaTeX, Typst, and Jupyter exports keep the slide
breaks.
Inside a notebook, `SlideView[{slide1, slide2, …}]` is an interactive slide
viewer.


### Editor Integration

Woxi ships a [Language Server Protocol] server for the Wolfram Language:

```sh
woxi lsp
```

It speaks LSP over stdin/stdout, which is how editors start it, and
provides

- **Diagnostics** — syntax errors, plus warnings on the symbols this
    interpreter does not implement, so you see what a script will not do
    before running it
- **Hover documentation** and **completion** for every built-in symbol,
    from the same registry the interpreter uses, and for the symbols the
    edited file defines itself
- **Signature help** inside a call's brackets, marking the argument
    being typed
- **Go to definition**, **find references**, occurrence highlighting and
    the **document outline**, computed from the file's assignments

Configure your editor to run `woxi lsp` for `.wl`, `.wls`, `.m` and `.nb`
files. For [Neovim]'s built-in client that is:

```lua
vim.lsp.config.woxi = {
  cmd = { "woxi", "lsp" },
  filetypes = { "wolfram" },
  root_markers = { ".git" },
}
vim.lsp.enable("woxi")
```

[Language Server Protocol]: https://microsoft.github.io/language-server-protocol/
[Neovim]: https://neovim.io


## CLI Comparison With [WolframScript]

[WolframScript]: https://www.wolfram.com/wolframscript/index.php.en

Woxi | WolframScript
--- | ---
`woxi eval "1 + 2"` | `wolframscript -code "1 + 2"`
`woxi run script.wls` | `wolframscript script.wls`
`woxi run notebook.nb` | *not supported* (can't run `.nb` files directly)
`woxi repl` | `wolframscript` (no arguments)
`woxi lsp` | *not supported* (no language server)


## Contributing

Contributions are very welcome!
Please feel free to submit a Pull Request.


### Testing

To run the test suite:

```sh
make test
```
