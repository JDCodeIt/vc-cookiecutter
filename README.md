# Cookie Cutter (OpenSCAD) — VectorCraft Exporter Plug-in

A VectorCraft WebAssembly exporter plug-in that converts vector paths into an OpenSCAD cookie cutter model (`.scad`). The generated `.scad` can be opened in OpenSCAD to preview, adjust parameters, and export an STL for 3D printing.

## What it does

- Exports selected document paths as an OpenSCAD cookie cutter script (`.scad`).
- Classifies paths by color into cutter parts:
  - **Red** — outer wall
  - **Green** — inner wall
  - **Black** — inside feature (detail, not cut all the way through)
  - **Cyan/Blue** — connector
- Uses the standard VectorCraft named color swatches (Red, Green, Black, Cyan) for reliable classification (including CMYK documents).
- Produces the same style of parametric OpenSCAD output as the original Inkscape extension (wall/feature heights, thickness, flare, cutting taper, optional demoulding plate).

## Status / warranty

This project was made to be useful, but it is provided as-is, with **no warranties** of any kind. Use at your own risk and verify generated models before printing.

## Origin

Derived from Alexander Pruss’s Inkscape extension “OpenSCAD cookie cutter file output”:  
https://inkscape.org/~arpruss/%E2%98%85openscad-cookie-cutter-file-output

## Installation (VectorCraft)

1. Build or obtain the plug-in WASM:
   - Source: this repository (root)
   - Build (requires Rust + `wasm32-unknown-unknown` target):
     ```sh
     RUSTFLAGS= cargo build --release --target wasm32-unknown-unknown
     ```
     or simply run `./build.sh`.
   - Output: `target/wasm32-unknown-unknown/release/vc_cookiecutter.wasm`
2. In VectorCraft, install the plug-in:
   - **Object > Plug-ins > Install Plug-in...** and select `vc_cookiecutter.wasm`.
3. Approve the requested permissions if prompted (`doc.read`, `export.write`).

## Usage

1. In VectorCraft, draw your cookie cutter artwork as paths (convert objects to paths; keep geometry simple).
2. Assign colors using the standard named swatches (Red, Green, Black, Cyan). Stroke and fill have different effects:
   - **Red stroke** — outside wall.
   - **Green stroke** — inside wall (hole).
   - **Black stroke** — inside detail (a wall that does not cut all the way through; marks the cookie but doesn’t cut it).
   - **Red or Green fill** — filled area at full wall height.
   - **Black fill** — filled area at inside-detail height.
   - **Blue/Cyan fill or stroke** — connector polygon/shape that keeps inside detail or inside walls connected to the outside wall.
3. Export the document as **Cookie Cutter (OpenSCAD)** / `.scad`.
4. Open the exported `.scad` in OpenSCAD.
5. Adjust parameters at the top of the file as needed (e.g. size/thickness), render, then export an STL for 3D printing.

Reference workflow details: https://wiki.stadtfabrikanten.org/books/integrated-into-default-importexport-menu/page/openscad-cookie-cutter-file-output

## License

MIT — see [LICENSE](LICENSE).
