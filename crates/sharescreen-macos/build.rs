//! 鏈結 macOS framework：CoreGraphics（顯示偵測）與 ApplicationServices（權限）。
fn main() {
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=ApplicationServices");
}
