fn main() {
    println!("cargo:rerun-if-changed=csrc/s7.c");
    println!("cargo:rerun-if-changed=csrc/s7.h");

    let mut build = cc::Build::new();
    build
        .file("csrc/s7.c")
        .include("csrc")
        .define("WITH_SYSTEM_EXTRAS", "0")
        .define("WITH_C_LOADER", "0")
        .define("WITH_MAIN", "0")
        .define("DISABLE_DEPRECATED", "0")
        .warnings(false);

    // On Windows/MinGW, make sure we don't try to use dlopen or POSIX-only features
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        build.define("WITH_C_LOADER", "0");
    }

    build.compile("s7");

    if target.contains("windows") {
        println!("cargo:rustc-link-lib=static=winpthread");
        println!("cargo:rustc-link-lib=static=unwind");

        println!("cargo:rerun-if-changed=csrc/aisleriot.rc");
        println!("cargo:rerun-if-changed=csrc/aisleriot.ico");

        let out_dir = std::env::var("OUT_DIR").unwrap();
        let rc_obj = std::path::Path::new(&out_dir).join("aisleriot_rc.o");
        let windres = std::env::var("WINDRES")
            .unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_string());
        let status = std::process::Command::new(&windres)
            .args(["-i", "csrc/aisleriot.rc", "-o"])
            .arg(&rc_obj)
            .args(["-O", "coff"])
            .status()
            .expect("failed to run windres");
        assert!(status.success(), "windres failed");
        println!("cargo:rustc-link-arg={}", rc_obj.display());
    } else {
        println!("cargo:rustc-link-lib=m");
    }
}
