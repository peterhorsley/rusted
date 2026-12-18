# RustEd

There are plenty of text editors out there, but most have become bloated, have
poor UI designs, are no longer maintained or have added sign-in or unhelpful
features (*cough* AI *cough*).  Plus, one feature they are all lacking is a solid 
tailing function which makes software dev / devops so much faster.  RustEd
is here to solve both of these problems.  

RustEd combines filterable file tailing with standard text editing features
(including ALT-key rectangular select) in a single lightweight application.
And the emphasis is on lightweight: it's designed to launch as fast as possible
(it's written in Rust), load huge files immediately (it uses a virtualized editor),
and has no installer (portable apps FTW).  The current build supports Windows,
however Linux and Mac support should be available soon.

<img src="dark-theme.jpg" width="40%">
<img src="light-theme.jpg" width="40%">

## Features

- Extremely fast loading, searching and scrolling of files of any size.
- Tailing mode for following live logs.
- Find / replace, with highlighted matches including whilst tailing.
- Tabbed editing, drag-and-drop opening and rectangular selection.
- Word wrap, hidden characters, JSON formatting, UI + editor zoom.
- Responsive file system browser when opening / saving files.
- Keyboard shortcuts for everything.

## Download

Download `RustEd.exe` from the [latest Windows release](https://github.com/peterhorsley/rusted/releases/latest).

Run the executable directly, or open a file from the command line:

```text
RustEd.exe [file] [-t]
```

Use `-t` to start tailing. 

## Build

Install the stable Rust toolchain, Git and Bash. On Windows, use the MSVC Rust
target, Visual Studio C++ build tools and Git for Windows (including Git Bash).
Build from a Git checkout:

```sh
cargo build --release --locked
```

On Windows, the executable is `target\release\RustEd.exe`.

## Tests

```sh
cargo test --locked
```

## License

RustEd is licensed under the [MIT License](LICENSE). The bundled Ubuntu font
is separately licensed under the [Ubuntu Font Licence](src/assets/Ubuntu-Font-Licence.txt).
