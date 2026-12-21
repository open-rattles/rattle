// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0
//! `assets [--minify-css] SOURCE OUTPUT`: copies every file under SOURCE into OUTPUT with
//! the hash of its content in its name, rewrites the references in its style
//! sheets to match (and with `--minify-css` takes out of them what a browser
//! does not need), and writes OUTPUT/assets.json, the map from each name to
//! its hashed one. Prints one line for each file: its name and its hashed
//! name.
//!
//! `assets --import-map PREFIX MANIFEST`: prints the import map for the
//! folder of MANIFEST served at PREFIX (`""` or such as `/assets`), for a
//! page's `<script type="importmap">`.

use std::path::Path;

use assets::{Manifest, Options};

fn fail(message: String) -> ! {
    eprintln!("assets: {message}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--import-map", prefix, manifest] => {
            let manifest = Manifest::read(Path::new(manifest)).unwrap_or_else(|e| fail(format!("{e:?}")));
            let map = manifest.import_map(prefix).unwrap_or_else(|| fail(format!("{prefix:?} is not \"\" or like /assets")));
            println!("{map}");
        }
        [flags @ .., source, output] if flags.len() <= 1 && flags.iter().all(|f| *f == "--minify-css") && !source.starts_with("--") => {
            let options = Options { minify_css: !flags.is_empty() };
            build(source, output, options)
        }
        _ => {
            eprintln!("usage: assets [--minify-css] SOURCE OUTPUT\n       assets --import-map PREFIX MANIFEST");
            std::process::exit(2);
        }
    }
}

fn build(source: &str, output: &str, options: Options) {
    match assets::build_with(Path::new(source), Path::new(output), options) {
        Ok(manifest) => {
            for (name, hashed) in manifest.iter() {
                println!("{name} {hashed}");
            }
        }
        Err(e) => fail(format!("{e:?}")),
    }
}
