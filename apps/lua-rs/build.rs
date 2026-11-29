use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let lua_dir = PathBuf::from("../../third-party/lua-for-myos")
        .canonicalize()
        .expect("Failed to get absolute path of lua-for-myos");

    for entry in fs::read_dir(&lua_dir).expect("Failed to read lua-for-myos") {
        let path = entry.expect("Failed to read directory entry").path();
        let is_source = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("c") | Some("h")
        );
        if is_source || path.file_name().is_some_and(|n| n == "Makefile.myos") {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }

    let status = Command::new("make")
        .arg("-C")
        .arg(&lua_dir)
        .args(["-f", "Makefile.myos", "liblua"])
        .status()
        .expect("Failed to run make");
    assert!(status.success(), "Failed to build liblua.a");

    println!("cargo:rustc-link-search=native={}", lua_dir.display());
    println!("cargo:rustc-link-lib=static=lua");

    let bindings = bindgen::Builder::default()
        .header_contents(
            "wrapper.h",
            "#include \"lua.h\"\n#include \"lauxlib.h\"\n#include \"lualib.h\"\n",
        )
        .clang_arg(format!("-I{}", lua_dir.display()))
        .clang_arg("-DARCH_MYOS")
        .allowlist_function("lua_.*|luaL_.*|luaopen_.*")
        .allowlist_type("lua_.*|luaL_.*")
        .allowlist_var("LUA_.*|LUAL_.*")
        .default_macro_constant_type(bindgen::MacroTypeVariation::Signed)
        .use_core()
        .generate()
        .expect("Failed to generate bindings");

    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_path.join("bindings.rs"))
        .expect("Failed to write bindings");
}
