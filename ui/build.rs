fn main() {
    // cef-rs copies libcef.so and its data files next to the binary.
    println!("cargo::rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
}
