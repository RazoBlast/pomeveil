use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/apple-products.txt");
    println!("cargo:rerun-if-changed=.apple-art");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut catalog = String::from("&[\n");
    for line in include_str!("assets/apple-products.txt").lines() {
        let key = line.split_whitespace().next().unwrap();
        let file = root.join(".apple-art").join(key);
        if file.is_file() {
            catalog.push_str(&format!("({key:?}, include_bytes!({file:?}) as &[u8]),\n"));
        }
    }
    catalog.push(']');
    fs::write(out.join("products.rs"), catalog).unwrap();
}
