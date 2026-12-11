fn main() {
    println!("cargo:rerun-if-env-changed=LOG");
    println!("cargo:rerun-if-env-changed=TRACE");
    println!("cargo:rerun-if-env-changed=TRACE_DETAIL");
    println!("cargo:rerun-if-env-changed=TICK_MS");
    println!("cargo:rerun-if-changed=src/linker.ld");
    println!("cargo:rerun-if-changed=src/entry.asm");
    println!("cargo:rerun-if-changed=src/trap/trap.S");
}
