fn main() {
    println!("cargo:rerun-if-changed=src/radar.c");
    cc::Build::new().file("src/radar.c").compile("radar");
}
