# Replicant web interface

A static web page that runs Replicant in the browser as WebAssembly. It is
deployed to GitHub Pages from `main` by `.github/workflows/pages.yml`. See
[`docs/design.md`](../docs/design.md#web-interface) for how it works.

## Requirements

- Rust with the WebAssembly target:

  ```sh
  rustup target add wasm32-unknown-unknown
  ```

- `wasm-bindgen-cli`, at exactly the version of the `wasm-bindgen` crate in
  `wasm/Cargo.toml` (currently 0.2.130):

  ```sh
  cargo install --locked wasm-bindgen-cli --version 0.2.130
  ```

- Node.js 20.19+ or 22.12+ (required by Vite), with npm.

## Running locally

```sh
cd web
npm install
npm run dev       # build the WebAssembly, then serve with live reload
```

`npm run dev` builds the WebAssembly once. After changing Rust code, run
`npm run wasm` to rebuild it.

To build the site as it is deployed, into `web/dist`:

```sh
npm run build     # WebAssembly, type check, and production bundle
npm run preview   # serve web/dist
```

## Upgrading wasm-bindgen

The `wasm-bindgen` crate and CLI must have the same version. To upgrade, change
the version in `wasm/Cargo.toml`, in both workflows (`.github/workflows/ci.yml`
and `pages.yml`), and in this file, then install the matching CLI.
